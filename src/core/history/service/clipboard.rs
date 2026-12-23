use super::{Command, SharedHistory};
use crate::core::history::storage::HistoryReader;
use crate::core::{
    history::{Capture, EntryId, Payload},
    settings::MIB,
};
use crate::platform::clipboard;
use std::{path::Path, sync::mpsc};
use std::{sync::Arc, time::Duration};

pub(super) fn capture_loop(
    root: &Path,
    shared: &SharedHistory,
    input: mpsc::Receiver<Command>,
    mut replay: HistoryReader,
    name: Option<String>,
    mut version: isize,
    mut last: u64,
) {
    let board = match clipboard::open(name.as_deref()) {
        Ok(board) => board,
        Err(error) => {
            unavailable(shared, input, error);
            return;
        }
    };
    let poll = Duration::from_millis(250);
    let mut delay = poll;
    loop {
        let command = match input.recv_timeout(delay) {
            Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(cmd) => Some(cmd),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
        };
        clipboard::capture_scope(|| {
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
                                prepare_capture(
                                    shared,
                                    &mut replay,
                                    EntryId(last),
                                    Arc::new(payload),
                                    None,
                                )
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
                                    state.enqueue(entry);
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
                    let result = shared
                        .payload(&mut replay, id)
                        .map_err(|_| "Item no longer available.")
                        .and_then(|payload| {
                            let count = board.write(&payload)?;
                            version = count;
                            last += 1;
                            let entry = prepare_capture(
                                shared,
                                &mut replay,
                                EntryId(last),
                                payload,
                                Some(id),
                            );
                            let mut state = shared.lock();
                            if entry.summary.byte_count <= state.settings.storage_mib * MIB {
                                state.enqueue(entry);
                                shared.wake.notify_one();
                            }
                            shared.notify();
                            Ok(())
                        });
                    let _ = reply.try_send(result);
                }
                _ => {}
            }
        });
    }
}

fn prepare_capture(
    shared: &SharedHistory,
    reader: &mut HistoryReader,
    id: EntryId,
    payload: Arc<Payload>,
    replayed: Option<EntryId>,
) -> Arc<Capture> {
    let mut capture = Capture::new(id, payload);
    if matches!(capture.payload.as_ref(), Payload::Image { .. }) && replayed.is_none() {
        return Arc::new(capture);
    }
    // Keep disk reads off the state lock. A pending copy may commit during
    // this check, so compare both the captured queue and persisted entries.
    let pending: Vec<_> = shared.lock().pending().cloned().collect();
    let saved = reader.duplicate_matches(&capture).unwrap_or_default();
    let mut matches: Vec<_> = saved.iter().map(|entry| entry.id).collect();
    let mut first_times: Vec<_> = saved.iter().map(|entry| entry.first_copied_ms).collect();
    let mut target = replayed;
    for earlier in pending.into_iter().rev() {
        let equal = match (capture.payload.as_ref(), earlier.payload.as_ref()) {
            (Payload::Text(a), Payload::Text(b)) => a == b,
            (Payload::Files(a), Payload::Files(b)) => a == b,
            _ => false,
        };
        if equal || replayed == Some(earlier.summary.id) {
            target.get_or_insert(earlier.summary.id);
            matches.push(earlier.summary.id);
            matches.extend(&earlier.superseded);
            first_times.push(earlier.summary.first_copied_ms);
        }
    }
    if let Some(id) = replayed
        && !matches.contains(&id)
    {
        first_times.push(reader.first_copied_ms(id).unwrap_or_default());
    }
    // A legacy match may predate all known copies, so its first time stays unknown.
    if let Some(first) = first_times
        .into_iter()
        .reduce(|a, b| a.zip(b).map(|(a, b)| a.min(b)))
    {
        capture.summary.first_copied_ms = first;
    }
    if let Some(id) = target.or_else(|| matches.iter().min_by_key(|id| id.0).copied()) {
        capture.summary.id = id;
        matches.retain(|candidate| *candidate != id);
        matches.sort_unstable_by_key(|id| id.0);
        matches.dedup();
        capture.superseded = matches;
    }
    Arc::new(capture)
}

fn unavailable(shared: &SharedHistory, input: mpsc::Receiver<Command>, error: &'static str) {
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
            Command::Copy(_entry, reply) => {
                let _ = reply.try_send(Err(error));
            }
        }
    }
}
