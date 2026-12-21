use gpui::App;

use super::change_history_shortcut;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::ui) enum ShortcutRecording {
    #[default]
    Idle,
    Waiting,
    Rejected,
}

impl ShortcutRecording {
    pub fn is_active(self) -> bool {
        self != Self::Idle
    }

    pub fn handle_key(
        &mut self,
        escape: bool,
        binding: impl FnOnce() -> Option<String>,
        cx: &mut App,
    ) {
        if escape {
            *self = Self::Idle;
        } else if let Some(binding) = binding() {
            *self = if change_history_shortcut(Some(binding), cx).is_ok() {
                Self::Idle
            } else {
                Self::Rejected
            };
        }
    }
}
