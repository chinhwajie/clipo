mod gpui;

use ::gpui::App;

use crate::core::history::HistoryService;

#[cfg(target_os = "linux")]
use super::gtk;

#[cfg(target_os = "linux")]
pub(super) use self::gpui::frame;
pub(super) use self::gpui::initialize;
#[cfg(target_os = "macos")]
pub(crate) use self::gpui::{dismiss_history_on_app_switch, quit_from_shortcut};

pub(super) const HISTORY_WINDOW_MOVABLE: bool =
    cfg!(any(target_os = "windows", target_os = "macos"));

#[derive(Clone, Copy)]
pub(super) enum WindowId {
    History,
    Settings,
    About,
}

impl WindowId {
    #[cfg(target_os = "linux")]
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::History => "history",
            Self::Settings => "settings",
            Self::About => "about",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::History => "Clipboard History",
            Self::Settings => "Clipo Settings",
            Self::About => "About Clipo",
        }
    }
}

pub(crate) fn show_history(cx: &mut App) {
    cx.global::<HistoryService>().check_now();
    #[cfg(target_os = "linux")]
    if gtk::available(cx) {
        gtk::window::show_history(cx);
        return;
    }
    self::gpui::show_history(cx);
}

pub(crate) fn show_settings(cx: &mut App) {
    #[cfg(target_os = "linux")]
    if gtk::available(cx) {
        gtk::window::show_settings(cx);
        return;
    }
    self::gpui::show_settings(cx);
}

pub(crate) fn show_about(cx: &mut App) {
    #[cfg(target_os = "linux")]
    if gtk::available(cx) {
        gtk::window::show_about(cx);
        return;
    }
    self::gpui::show_about(cx);
}
