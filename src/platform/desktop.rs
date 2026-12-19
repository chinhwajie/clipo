use async_channel::Receiver;
use gpui::{App, Global};
use tray_icon::TrayIcon;

#[cfg(target_os = "macos")]
use super::focus::{ApplicationActivationObserver, ExternalApplication};
use super::{
    hotkey::GlobalShortcuts,
    tray::{self, TrayAction},
};

pub(crate) enum DesktopEvent {
    OpenHistory,
    OpenSettings,
    Quit,
    ShortcutPressed(u32),
    #[cfg(target_os = "macos")]
    ForegroundChanged(ExternalApplication),
}

struct Desktop {
    shortcuts: GlobalShortcuts,
    _tray: Option<TrayIcon>,
    #[cfg(target_os = "macos")]
    _activation_observer: ApplicationActivationObserver,
}

impl Global for Desktop {}

pub(crate) fn initialize(cx: &mut App) -> Receiver<DesktopEvent> {
    #[cfg(target_os = "macos")]
    set_application_icon();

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
            TrayAction::Quit => DesktopEvent::Quit,
        };
        let _ = sender.try_send(event);
    });
    cx.set_global(Desktop {
        shortcuts,
        _tray: tray,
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

#[cfg(target_os = "macos")]
fn set_application_icon() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../../assets/clipo-icon.png"));
    let Some(icon) = NSImage::initWithData(main_thread.alloc::<NSImage>(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(main_thread);
    // SAFETY: AppKit is called on the main thread with an owned NSImage.
    unsafe { app.setApplicationIconImage(Some(&icon)) };
}
