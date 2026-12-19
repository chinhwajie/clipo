mod entry;
mod service;
mod storage;

pub(crate) use entry::{
    EntryId, EntryKind, EntrySummary, ImageSource, Page, Payload, display_files,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) use entry::{MAX_FILES, MAX_IMAGE, file_path};
pub(crate) use service::HistoryService;

use entry::{Capture, PAGE, pending_overlay};
