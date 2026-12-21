mod about;
mod components;
#[cfg(target_os = "linux")]
mod gtk;
mod history;
mod search;
mod settings;
mod shortcuts;
mod theme;
mod updates;
mod window;

use gpui::{App, Global};

use crate::core::{history::HistoryService, settings::Settings};

#[cfg(target_os = "macos")]
pub(crate) use shortcuts::QuitShortcut;
pub(crate) use shortcuts::{
    CheckForUpdates, CloseWindow, FocusSearch, OpenAbout, OpenSettings, Quit,
};
pub(crate) use updates::{check_for_updates, open_update_from_tray};
#[cfg(target_os = "macos")]
pub(crate) use window::{dismiss_history_on_app_switch, quit_from_shortcut};
pub(crate) use window::{show_about, show_history, show_settings};

impl Global for HistoryService {}

pub(crate) fn initialize(
    history: HistoryService,
    events: async_channel::Receiver<()>,
    settings: Settings,
    cx: &mut App,
) {
    theme::apply(settings.theme, cx);
    shortcuts::initialize(settings, cx);
    history::geometry::initialize(cx);
    window::initialize(cx);
    updates::initialize(cx);
    cx.set_global(history);
    #[cfg(target_os = "linux")]
    if let Err(error) = gtk::initialize(cx) {
        eprintln!("Clipo could not start GTK: {error:#}");
    }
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
        #[cfg(target_os = "linux")]
        if gtk::available(cx) {
            history::gtk::remember_open_geometry(cx);
        }
        history::geometry::save(cx);
        let history = cx.global::<HistoryService>();
        history.configure(cx.global::<Settings>().clone());
        let stopped = history.stop();
        async move {
            let _ = stopped.recv().await;
        }
    })
    .detach();
}
