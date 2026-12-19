use super::*;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::platform::clipboard::Board;
use crate::storage::{self, Database, Reader};
use anyhow::{Result, ensure};
use image::{ImageFormat, ImageReader, Limits};
use std::{path::Path, thread, time::Duration};

#[cfg(target_os = "macos")]
fn clipboard_scope<T>(work: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| work())
}

#[cfg(target_os = "windows")]
fn clipboard_scope<T>(work: impl FnOnce() -> T) -> T {
    work()
}

pub(super) fn run(
    root: &Path,
    shared: Arc<Shared>,
    requests: Requests,
    board: Option<String>,
    initial: isize,
) -> Result<()> {
    let mut db = Database::open(root)?;
    let settings = shared.lock().settings.clone();
    db.commit(&[], &settings)?;
    let last = db.last_id()?;
    let (stats, recent) = db.recent()?;
    {
        let mut state = shared.lock();
        state.saved = stats;
        state.recent = recent;
    }
    shared.notify();
    let Requests {
        input,
        queries,
        previews,
    } = requests;
    let images = Reader::open(root)?;
    let reader = Reader::open(root)?;
    let replay = Reader::open(root)?;
    let service = shared.clone();
    thread::spawn(move || read_loop(reader, service, queries));
    let service = shared.clone();
    thread::spawn(move || preview_loop(images, service, previews));
    let service = shared.clone();
    let path = root.to_owned();
    thread::spawn(move || {
        capture_loop(&path, &service, input, replay, board, initial, last);
        service.lock().stopping = true;
        service.wake.notify_one();
    });
    write_loop(root, &shared, &mut db);
    Ok(())
}

fn write_loop(root: &Path, shared: &Shared, db: &mut Database) {
    loop {
        let (batch, settings, save_settings) = {
            let mut state = shared.lock();
            while state.queue.is_empty() && !state.settings_changed {
                if state.stopping {
                    return;
                }
                state = shared.wake.wait(state).unwrap();
            }
            state.batch();
            (
                state.writing.clone(),
                state.settings.clone(),
                std::mem::take(&mut state.settings_changed),
            )
        };
        let settings_failed = save_settings && storage::save_settings(root, &settings).is_err();
        let mut committed = false;
        for delay in [0, 50, 150] {
            if delay > 0 {
                thread::sleep(Duration::from_millis(delay));
            }
            if db.commit(&batch, &settings).is_ok() {
                committed = true;
                break;
            }
        }
        let fresh = db.recent();
        {
            let mut state = shared.lock();
            state.writing.clear();
            state.write_error = if !committed {
                Some("Not saved · check free disk space")
            } else if settings_failed {
                Some("Settings could not be saved")
            } else {
                None
            };
            if let Ok((stats, recent)) = fresh {
                state.saved = stats;
                state.recent = recent;
            } else {
                state.write_error = Some("History refresh failed");
            }
        }
        shared.notify();
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn capture_loop(
    root: &Path,
    shared: &Shared,
    input: mpsc::Receiver<Command>,
    replay: Reader,
    name: Option<String>,
    mut version: isize,
    mut last: u64,
) {
    #[cfg(target_os = "macos")]
    let board = clipboard_scope(|| Board::open(name.as_deref()));
    #[cfg(target_os = "windows")]
    let board = match Board::open() {
        Ok(board) => board,
        Err(error) => {
            unavailable(shared, input, error);
            return;
        }
    };
    let _ = name;
    let poll = Duration::from_millis(250);
    let mut delay = poll;
    loop {
        let command = match input.recv_timeout(delay) {
            Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(cmd) => Some(cmd),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
        };
        clipboard_scope(|| {
            delay = poll;
            if let Some(current) = board.change_since(version) {
                let settings = {
                    let mut state = shared.lock();
                    state.reading = true;
                    state.warning = None;
                    state.settings.clone()
                };
                shared.notify();
                let capture = board
                    .capture(root, &settings, current)
                    .map(|(observed, value)| {
                        let value = value.map(|payload| {
                            payload.filter(|_| observed != version).map(|payload| {
                                last += 1;
                                Arc::new(Capture::new(EntryId(last), payload))
                            })
                        });
                        (observed, value)
                    });
                let mut state = shared.lock();
                state.reading = capture.is_err();
                match capture {
                    Ok((observed, value)) => {
                        version = observed;
                        match value {
                            Ok(Some(entry)) => {
                                if entry.summary.byte_count <= state.settings.storage_mib * MIB {
                                    state.queue.push_back(entry);
                                    state.trim_buffer();
                                    shared.wake.notify_one();
                                } else {
                                    state.warning = Some("Copy exceeds storage limit");
                                }
                            }
                            Ok(None) => {}
                            Err(error) => state.warning = Some(error),
                        }
                    }
                    Err(error) => {
                        delay =
                            Duration::from_millis(if cfg!(target_os = "macos") { 1 } else { 25 });
                        state.warning = Some(error);
                    }
                }
                shared.notify();
            }
            match command {
                Some(Command::Check(ticket)) => {
                    shared.lock().checked = ticket;
                    shared.notify();
                }
                Some(Command::Copy(id, reply)) if !reply.is_closed() => {
                    let result = if let Some(entry) = shared.pending(id) {
                        board.write(&entry.payload)
                    } else {
                        replay
                            .payload(id)
                            .map_err(|_| "Item no longer available.")
                            .and_then(|value| board.write(&value))
                    };
                    let _ = reply.try_send(result.map(|count| version = count));
                }
                _ => {}
            }
        });
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn capture_loop(
    _: &Path,
    shared: &Shared,
    input: mpsc::Receiver<Command>,
    _: Reader,
    _: Option<String>,
    _: isize,
    _: u64,
) {
    unavailable(
        shared,
        input,
        "Clipboard capture is unavailable on this platform",
    );
}

#[cfg(not(target_os = "macos"))]
fn unavailable(shared: &Shared, input: mpsc::Receiver<Command>, error: &'static str) {
    shared.lock().warning = Some(error);
    shared.notify();
    while let Ok(command) = input.recv() {
        match command {
            Command::Stop => break,
            Command::Check(ticket) => {
                let mut state = shared.lock();
                state.checked = ticket;
                shared.notify();
            }
            Command::Copy(_, reply) => {
                let _ = reply.try_send(Err(error));
            }
        }
    }
}

fn read_loop(reader: Reader, shared: Arc<Shared>, requests: mpsc::Receiver<Query>) {
    while let Ok(Query {
        before,
        text,
        mode,
        result,
    }) = requests.recv()
    {
        if result.is_closed() {
            continue;
        }
        let pending = shared.lock().pending().cloned().collect::<Vec<_>>();
        let page = reader.page(before, &text, mode, &pending, || result.is_closed());
        let _ = result.try_send(page.map_err(|_| "Search unavailable."));
    }
}

// Large screenshot decoding cannot delay a text search or a pasteboard probe.
fn preview_loop(reader: Reader, shared: Arc<Shared>, requests: mpsc::Receiver<Preview>) {
    while let Ok(Preview(id, result)) = requests.recv() {
        if result.is_closed() {
            continue;
        }
        let preview = if let Some(entry) = shared.pending(id) {
            thumbnail(&entry.payload)
        } else {
            reader.payload(id).and_then(|payload| thumbnail(&payload))
        };
        let _ = result.try_send(preview.map_err(|_| "Preview unavailable"));
    }
}

fn thumbnail(payload: &Payload) -> Result<image::RgbaImage> {
    let Payload::Image { source, format, .. } = payload else {
        anyhow::bail!("Not an image")
    };
    let format = match format.as_str() {
        "public.png" => ImageFormat::Png,
        "public.tiff" => ImageFormat::Tiff,
        "public.jpeg" => ImageFormat::Jpeg,
        _ => anyhow::bail!("Unknown format"),
    };
    let mut reader = ImageReader::open(source.path())?;
    reader.set_format(format);
    let mut limits = Limits::default();
    limits.max_alloc = Some(80 * MIB as u64);
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    ensure!(
        image::ImageDecoder::total_bytes(&decoder) <= 64 * MIB as u64,
        "Too many pixels"
    );
    let image = image::DynamicImage::from_decoder(decoder)?;
    let mut pixels = image.thumbnail(384, 384).into_rgba8();
    // GPUI's native atlas uses BGRA. Keep only the selected thumbnail alive.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(pixels)
}
