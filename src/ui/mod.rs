mod about;
mod components;
mod history;
#[cfg(target_os = "linux")]
mod linux_window;
mod search;
mod settings;
mod shortcuts;
mod theme;
mod updates;
mod window_manager;

use gpui::{App, Global};

use crate::core::{history::HistoryService, settings::Settings};

#[cfg(target_os = "macos")]
pub(crate) use shortcuts::QuitShortcut;
pub(crate) use shortcuts::{
    CheckForUpdates, CloseWindow, FocusSearch, OpenAbout, OpenSettings, Quit,
};
pub(crate) use window_manager::{
    check_for_updates, open_update_from_tray, show_about, show_history, show_settings,
};
#[cfg(target_os = "macos")]
pub(crate) use window_manager::{dismiss_history_on_app_switch, quit_from_shortcut};

impl Global for HistoryService {}

pub(crate) fn initialize(
    history: HistoryService,
    events: async_channel::Receiver<()>,
    settings: Settings,
    cx: &mut App,
) {
    theme::apply(settings.theme, cx);
    shortcuts::initialize(settings, cx);
    window_manager::initialize(cx);
    updates::initialize(cx);
    cx.set_global(history);
    cx.observe_global::<Settings>(|cx| {
        cx.global::<HistoryService>()
            .configure(cx.global::<Settings>().clone());
    })
    .detach();
    cx.spawn(async move |cx| {
        while events.recv().await.is_ok() {
            cx.update(|cx| {
                cx.global_mut::<HistoryService>();
            });
        }
    })
    .detach();
    cx.on_app_quit(|cx| {
        window_manager::save_history_geometry(cx);
        let history = cx.global::<HistoryService>();
        history.configure(cx.global::<Settings>().clone());
        let stopped = history.stop();
        async move {
            let _ = stopped.recv().await;
        }
    })
    .detach();
}
