#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::{EditorState, HistoryKey};
use super::{SearchCommand, SearchEvent};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(in crate::ui) use linux::SearchField;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(in crate::ui) use native::SearchField;
