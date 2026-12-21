//! The search editor owns text, selection, composition and keyboard focus.
//! Its public query is the last committed text. Clear resets both the native
//! editor and that query. Commands and text changes reach the panel in order.

use ::gpui::Keystroke;

mod gpui;

pub(super) use self::gpui::SearchField;

/// History panel commands emitted by an editor when its input method has
/// finished handling the key. Editing and composition belong to the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchCommand {
    Previous,
    Next,
    PreviousPage,
    NextPage,
    FirstPage,
    LastPage,
    ShowPreview,
    HidePreview,
    Copy,
    Cancel,
}

pub(super) enum HistoryKey {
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
            page_modifier: key.modifiers.alt
                && !key.modifiers.control
                && !key.modifiers.platform
                && !key.modifiers.shift,
            boundary_modifier: !key.modifiers.alt
                && !key.modifiers.shift
                && if cfg!(target_os = "macos") {
                    key.modifiers.platform && !key.modifiers.control
                } else {
                    key.modifiers.control && !key.modifiers.platform
                },
        })
    }
}

impl HistoryKey {
    pub(super) fn command(self, state: impl FnOnce() -> EditorState) -> Option<SearchCommand> {
        Some(match self {
            Self::Up | Self::Down => {
                let state = state();
                match (self, state.page_modifier, state.boundary_modifier) {
                    (Self::Up, _, true) => SearchCommand::FirstPage,
                    (Self::Down, _, true) => SearchCommand::LastPage,
                    (Self::Up, true, _) => SearchCommand::PreviousPage,
                    (Self::Down, true, _) => SearchCommand::NextPage,
                    (Self::Up, _, _) => SearchCommand::Previous,
                    _ => SearchCommand::Next,
                }
            }
            Self::Enter => SearchCommand::Copy,
            Self::Escape => SearchCommand::Cancel,
            Self::Left | Self::Right => {
                let EditorState {
                    has_text, modified, ..
                } = state();
                if has_text || modified {
                    return None;
                }
                match self {
                    Self::Left => SearchCommand::HidePreview,
                    _ => SearchCommand::ShowPreview,
                }
            }
        })
    }
}

pub(super) struct EditorState {
    pub has_text: bool,
    pub modified: bool,
    pub page_modifier: bool,
    pub boundary_modifier: bool,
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

    #[test]
    fn alt_arrows_jump_pages_with_or_without_search_text() {
        for has_text in [false, true] {
            for (binding, expected) in [
                ("alt-down", SearchCommand::NextPage),
                ("alt-up", SearchCommand::PreviousPage),
                ("down", SearchCommand::Next),
                ("up", SearchCommand::Previous),
            ] {
                let key = Keystroke::parse(binding).unwrap();
                assert_eq!(
                    SearchCommand::from_keystroke(&key, has_text),
                    Some(expected)
                );
            }
        }
    }

    #[test]
    fn boundary_shortcuts_go_to_first_and_last_page() {
        let [up, down] = if cfg!(target_os = "macos") {
            ["cmd-up", "cmd-down"]
        } else {
            ["ctrl-up", "ctrl-down"]
        };
        for (key, expected) in [
            (up, SearchCommand::FirstPage),
            (down, SearchCommand::LastPage),
        ] {
            let key = Keystroke::parse(key).unwrap();
            assert_eq!(SearchCommand::from_keystroke(&key, true), Some(expected));
        }
    }
}
