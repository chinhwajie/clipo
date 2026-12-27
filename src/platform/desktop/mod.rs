#[cfg(target_os = "linux")]
pub(crate) mod gtk_taskbar_icon;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
pub(crate) mod taskbar_icon;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::{APP_ID, window_icon};
#[cfg(target_os = "macos")]
pub(super) use macos::appkit_window;
#[cfg(target_os = "macos")]
pub(crate) use macos::quit_key::{QuitKeyEvent, QuitKeyMonitor};
#[cfg(target_os = "windows")]
pub(crate) use windows::lock_instance;

use async_channel::Receiver;
use gpui::{App, Application, Global, QuitMode, Window};

use crate::core::settings::Settings;

#[cfg(target_os = "macos")]
use super::focus::{ApplicationActivationObserver, ExternalApplication};
use super::{
    global_shortcuts::GlobalShortcuts,
    tray::{self, StatusMenu},
};

pub(crate) enum DesktopCommand {
    OpenHistory,
    OpenSettings,
    OpenAbout,
    CheckForUpdates,
    OpenUpdateFromTray,
    Quit,
}

pub(crate) enum DesktopEvent {
    Command(DesktopCommand),
    ShortcutPressed(u32),
    #[cfg(target_os = "macos")]
    ForegroundChanged(ExternalApplication),
}

struct Desktop {
    shortcuts: GlobalShortcuts,
    tray: Option<StatusMenu>,
    #[cfg(target_os = "linux")]
    dock_requests: async_channel::Sender<linux::DockRequest>,
    #[cfg(target_os = "macos")]
    _activation_observer: ApplicationActivationObserver,
}

impl Global for Desktop {}

pub(crate) fn application(settings: &Settings) -> Application {
    #[cfg(target_os = "macos")]
    macos::prepare_text_input();
    let app = gpui_platform::application().with_quit_mode(QuitMode::Explicit);
    taskbar_icon::configure_application(app, settings)
}

pub(crate) fn configure_window(window: &mut Window, cx: &App) {
    #[cfg(target_os = "linux")]
    window.set_app_id(APP_ID);
    #[cfg(target_os = "windows")]
    windows::apply_window_icon(window);
    taskbar_icon::window_opened(window, cx);
}

pub(crate) fn activate_history_window(window: &Window, _cx: &App) {
    #[cfg(target_os = "windows")]
    windows::activate_history_window(window, _cx);
    #[cfg(not(target_os = "windows"))]
    window.activate_window();
}

pub(crate) fn initialize(cx: &mut App) -> Receiver<DesktopEvent> {
    #[cfg(target_os = "macos")]
    macos::set_unbundled_application_icon();
    #[cfg(target_os = "linux")]
    let dock_requests = {
        cx.set_app_identity(APP_ID, "Clipo");
        let (sender, receiver) = async_channel::unbounded();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_| linux::run_dock_requests(receiver, executor).await)
            .detach();
        sender
    };

    cx.set_global(taskbar_icon::TaskbarIconState::default());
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
    let tray = tray::create(move |command| {
        let _ = sender.try_send(DesktopEvent::Command(command));
    });
    cx.set_global(Desktop {
        shortcuts,
        tray,
        #[cfg(target_os = "linux")]
        dock_requests,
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

pub(crate) fn update_menu_label(label: &str, cx: &App) {
    if let Some(tray) = cx
        .try_global::<Desktop>()
        .and_then(|desktop| desktop.tray.as_ref())
    {
        tray.set_update_label(label);
    }
}
