//! The search editor owns text, selection, composition and keyboard focus.
//! Its public query is the last committed text. Clear resets both the native
//! editor and that query. Commands and text changes reach the panel in order.

use gpui::Keystroke;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchCommand {
    Previous,
    Next,
    ShowPreview,
    HidePreview,
    Copy,
    Cancel,
}

enum HistoryKey {
    Up,
    Down,
    Enter,
    Escape,
    Left,
    Right,
}

impl SearchCommand {
    pub fn from_keystroke(key: &Keystroke, has_text: bool) -> Option<Self> {
        let history_key = match key.key.as_str() {
            "up" => HistoryKey::Up,
            "down" => HistoryKey::Down,
            "enter" => HistoryKey::Enter,
            "escape" => HistoryKey::Escape,
            "left" => HistoryKey::Left,
            "right" => HistoryKey::Right,
            _ => return None,
        };
        history_key.command(|| EditorState {
            has_text,
            modified: key.modifiers.modified(),
        })
    }
}

impl HistoryKey {
    fn command(self, state: impl FnOnce() -> EditorState) -> Option<SearchCommand> {
        if matches!(self, Self::Left | Self::Right) {
            let EditorState { has_text, modified } = state();
            if has_text || modified {
                return None;
            }
        }
        Some(match self {
            Self::Up => SearchCommand::Previous,
            Self::Down => SearchCommand::Next,
            Self::Enter => SearchCommand::Copy,
            Self::Escape => SearchCommand::Cancel,
            Self::Left => SearchCommand::HidePreview,
            Self::Right => SearchCommand::ShowPreview,
        })
    }
}

struct EditorState {
    has_text: bool,
    modified: bool,
}

pub(super) enum SearchEvent {
    QueryChanged,
    Command(SearchCommand),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_arrows_leave_text_editing_to_the_editor() {
        for (binding, has_text, expected) in [
            ("right", false, Some(SearchCommand::ShowPreview)),
            ("left", false, Some(SearchCommand::HidePreview)),
            ("left", true, None),
            ("alt-right", false, None),
            ("down", true, Some(SearchCommand::Next)),
        ] {
            let key = Keystroke::parse(binding).unwrap();
            assert_eq!(SearchCommand::from_keystroke(&key, has_text), expected);
        }
    }
}
