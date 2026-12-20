use gpui::{App, Application, Global, Task, Window};

use crate::core::settings::Settings;

#[cfg(target_os = "linux")]
use super::linux::TaskbarIcon as Native;
#[cfg(target_os = "macos")]
use super::macos::TaskbarIcon as Native;
#[cfg(target_os = "windows")]
use super::windows::TaskbarIcon as Native;

pub(super) type Change = Result<(), &'static str>;

/// A backend changes the running app's Dock or taskbar presence, leaving its
/// tray or menu bar entry available. It owns platform capabilities and errors.
pub(super) trait Backend<W = Window> {
    /// Set native launch behavior before the application starts, when needed.
    fn configure_application(app: Application, _hidden: bool) -> Application {
        app
    }

    fn control(window: &W) -> Option<Control>;
    fn apply(hidden: bool, window: &W, cx: &mut App) -> Task<Change>;

    /// Apply the effective preference to a new top-level window, when needed.
    fn window_opened(_hidden: bool, _window: &W, _cx: &App) {}
}

pub(crate) struct Control {
    pub label: &'static str,
    pub help: &'static str,
}

#[derive(Default)]
pub(crate) struct TaskbarIconState {
    pending: Option<bool>,
    error: Option<&'static str>,
}

impl Global for TaskbarIconState {}

pub(super) fn configure_application(app: Application, settings: &Settings) -> Application {
    Native::configure_application(app, settings.hide_taskbar_icon)
}

pub(crate) fn control(window: &Window) -> Option<Control> {
    Native::control(window)
}

pub(crate) fn error(cx: &App) -> Option<&'static str> {
    cx.global::<TaskbarIconState>().error
}

/// Accept one change at a time and persist it only after the backend succeeds.
/// The operation lives with the app, even if the initiating window closes.
pub(crate) fn toggle(window: &Window, cx: &mut App) {
    if Native::control(window).is_some() {
        change(cx, |hidden, cx| Native::apply(hidden, window, cx));
    }
}

pub(crate) fn change(cx: &mut App, apply: impl FnOnce(bool, &mut App) -> Task<Change>) {
    if pending(cx) {
        return;
    }

    let hidden = !cx.global::<Settings>().hide_taskbar_icon;
    *cx.global_mut::<TaskbarIconState>() = TaskbarIconState {
        pending: Some(hidden),
        error: None,
    };
    let change = apply(hidden, cx);
    cx.spawn(async move |cx| {
        let result = change.await;
        cx.update(|cx| {
            if result.is_ok() {
                cx.global_mut::<Settings>().hide_taskbar_icon = hidden;
            }
            *cx.global_mut::<TaskbarIconState>() = TaskbarIconState {
                pending: None,
                error: result.err(),
            };
        });
    })
    .detach();
}

pub(crate) fn pending(cx: &App) -> bool {
    cx.global::<TaskbarIconState>().pending.is_some()
}

pub(super) fn effective(cx: &App) -> bool {
    cx.global::<TaskbarIconState>()
        .pending
        .unwrap_or(cx.global::<Settings>().hide_taskbar_icon)
}

pub(super) fn window_opened(window: &Window, cx: &App) {
    Native::window_opened(effective(cx), window, cx);
}

/// Visit app-owned top-level windows, including the window already borrowed
/// by the Settings click handler.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(super) fn app_windows<T>(
    current: &Window,
    cx: &mut App,
    mut value: impl FnMut(&Window) -> Option<T>,
) -> Vec<T> {
    let mut values: Vec<_> = value(current).into_iter().collect();
    let current_id = current.window_handle();
    for handle in cx
        .windows()
        .into_iter()
        .filter(|handle| *handle != current_id)
    {
        let _ = handle.update(cx, |_, window, _| {
            values.extend(value(window));
        });
    }
    values
}
