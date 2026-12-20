use super::clipboard_worker::capture_loop;
use super::{Preview, Query, Requests, SharedHistory};
use crate::{
    core::{
        history::{
            Payload,
            storage::{HistoryReader, HistoryWriter},
        },
        settings::file,
    },
    platform::image_preview,
};
use anyhow::Result;
use std::{
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};

pub(super) fn run(
    root: &Path,
    shared: Arc<SharedHistory>,
    requests: Requests,
    board: Option<String>,
    initial: isize,
) -> Result<()> {
    let mut db = HistoryWriter::open(root)?;
    let settings = shared.lock().settings.clone();
    db.commit(&[], &settings)?;
    let last = db.last_copy_order()?;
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
    let images = HistoryReader::open(root)?;
    let reader = HistoryReader::open(root)?;
    let replay = HistoryReader::open(root)?;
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

fn write_loop(root: &Path, shared: &SharedHistory, db: &mut HistoryWriter) {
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
        let settings_failed = save_settings && file::save(root, &settings).is_err();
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

fn read_loop(reader: HistoryReader, shared: Arc<SharedHistory>, requests: mpsc::Receiver<Query>) {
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
fn preview_loop(
    reader: HistoryReader,
    shared: Arc<SharedHistory>,
    requests: mpsc::Receiver<Preview>,
) {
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
    image_preview::load(source.path(), format)
}
