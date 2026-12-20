//! The search editor owns text, selection, composition and keyboard focus.
//! Its public query is the last committed text. Clear resets both the native
//! editor and that query. Commands and text changes reach the panel in order.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(super) use linux::SearchField;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(super) use native::SearchField;

/// History panel commands emitted by an editor when its input method has
/// finished handling the key. Editing and composition belong to the editor.
#[derive(Clone, Copy)]
pub(super) enum SearchCommand {
    Previous,
    Next,
    ShowPreview,
    HidePreview,
    Copy,
    Cancel,
}

impl SearchCommand {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "up" => Some(Self::Previous),
            "down" => Some(Self::Next),
            "enter" => Some(Self::Copy),
            "escape" => Some(Self::Cancel),
            _ => None,
        }
    }

    pub fn preview_from_key(key: &str) -> Option<Self> {
        match key {
            "left" => Some(Self::HidePreview),
            "right" => Some(Self::ShowPreview),
            _ => None,
        }
    }
}

pub(super) enum SearchEvent {
    QueryChanged,
    Command(SearchCommand),
}
