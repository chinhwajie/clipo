mod components;
mod history_panel;
mod key_bindings;
mod search_field;
mod settings_view;
mod theme;
mod windows;

use gpui::{App, Global};

use crate::application::{engine::History, settings::Settings};

pub(crate) use key_bindings::{CloseWindow, FocusSearch, OpenSettings, Quit};
#[cfg(target_os = "macos")]
pub(crate) use windows::dismiss_history_on_app_switch;
pub(crate) use windows::{show_history, show_settings};

impl Global for History {}

pub(crate) fn initialize(
    history: History,
    events: async_channel::Receiver<()>,
    settings: Settings,
    cx: &mut App,
) {
    key_bindings::initialize(settings, cx);
    windows::initialize(cx);
    cx.set_global(history);
    cx.observe_global::<Settings>(|cx| {
        cx.global::<History>()
            .configure(cx.global::<Settings>().clone());
    })
    .detach();
    cx.spawn(async move |cx| {
        while events.recv().await.is_ok() {
            cx.update(|cx| {
                cx.global_mut::<History>();
            });
        }
    })
    .detach();
    cx.on_app_quit(|cx| {
        let stopped = cx.global::<History>().stop();
        async move {
            let _ = stopped.recv().await;
        }
    })
    .detach();
}
