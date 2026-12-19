mod components;
mod history;
mod search;
mod settings;
mod shortcuts;
mod theme;
mod window_manager;

use gpui::{App, Global};

use crate::core::{history::HistoryService, settings::Settings};

pub(crate) use shortcuts::{CloseWindow, FocusSearch, OpenSettings, Quit};
#[cfg(target_os = "macos")]
pub(crate) use window_manager::dismiss_history_on_app_switch;
pub(crate) use window_manager::{show_history, show_settings};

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
        let stopped = cx.global::<HistoryService>().stop();
        async move {
            let _ = stopped.recv().await;
        }
    })
    .detach();
}
