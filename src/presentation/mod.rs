mod components;
mod history_panel;
mod key_bindings;
mod search_field;
mod settings_view;
mod theme;
mod windows;

use gpui::App;

use crate::application::history::HistorySource;

pub(crate) use key_bindings::{CloseWindow, FocusSearch, OpenSettings, Quit};
#[cfg(target_os = "macos")]
pub(crate) use windows::dismiss_history_on_app_switch;
pub(crate) use windows::{show_history, show_settings};

pub(crate) fn initialize(source: impl HistorySource + 'static, cx: &mut App) {
    key_bindings::initialize(cx);
    windows::initialize(source, cx);
}
