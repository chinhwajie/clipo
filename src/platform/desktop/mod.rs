#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub(super) use macos::appkit_window;
#[cfg(target_os = "macos")]
pub(crate) use macos::quit_key::{QuitKeyEvent, QuitKeyMonitor};
#[cfg(target_os = "macos")]
pub(crate) use macos::{prepare_text_input, set_dock_icon_hidden};
#[cfg(target_os = "windows")]
pub(crate) use windows::apply_window_icon;

use async_channel::Receiver;
use gpui::{App, Global};

#[cfg(target_os = "macos")]
use super::focus::{ApplicationActivationObserver, ExternalApplication};
use super::{
    global_shortcuts::GlobalShortcuts,
    tray::{self, StatusMenu, TrayAction},
};

pub(crate) enum DesktopEvent {
    OpenHistory,
    OpenSettings,
    OpenAbout,
    CheckForUpdates,
    Quit,
    ShortcutPressed(u32),
    #[cfg(target_os = "macos")]
    ForegroundChanged(ExternalApplication),
}

struct Desktop {
    shortcuts: GlobalShortcuts,
    tray: Option<StatusMenu>,
    #[cfg(target_os = "macos")]
    _activation_observer: ApplicationActivationObserver,
}

impl Global for Desktop {}

pub(crate) fn initialize(cx: &mut App) -> Receiver<DesktopEvent> {
    #[cfg(target_os = "macos")]
    macos::set_application_icon();

    let (sender, receiver) = async_channel::unbounded();

    let hotkey_events = sender.clone();
    let shortcuts = GlobalShortcuts::new(move |id| {
        let _ = hotkey_events.try_send(DesktopEvent::ShortcutPressed(id));
    });
    #[cfg(target_os = "macos")]
    let activation_observer = {
        let sender = sender.clone();
        ApplicationActivationObserver::new(move |application| {
            let _ = sender.try_send(DesktopEvent::ForegroundChanged(application));
        })
    };
    let tray = tray::create(move |action| {
        let event = match action {
            TrayAction::OpenHistory => DesktopEvent::OpenHistory,
            TrayAction::OpenSettings => DesktopEvent::OpenSettings,
            TrayAction::OpenAbout => DesktopEvent::OpenAbout,
            TrayAction::CheckForUpdates => DesktopEvent::CheckForUpdates,
            TrayAction::Quit => DesktopEvent::Quit,
        };
        let _ = sender.try_send(event);
    });
    cx.set_global(Desktop {
        shortcuts,
        tray,
        #[cfg(target_os = "macos")]
        _activation_observer: activation_observer,
    });
    receiver
}

pub(crate) fn set_shortcut(binding: Option<&str>, cx: &mut App) -> Result<bool, String> {
    cx.global_mut::<Desktop>().shortcuts.replace(binding)
}

pub(crate) fn matches_shortcut(id: u32, cx: &App) -> bool {
    cx.global::<Desktop>().shortcuts.matches(id)
}

pub(crate) fn has_global_shortcut(cx: &App) -> bool {
    cx.global::<Desktop>().shortcuts.is_registered()
}

pub(crate) fn indicate_update(available: bool, cx: &App) {
    if let Some(tray) = &cx.global::<Desktop>().tray {
        tray.indicate_update(available);
    }
}
