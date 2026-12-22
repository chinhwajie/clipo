#[cfg(target_os = "linux")]
pub(in crate::ui) mod frame;

use gpui::{
    App, AppContext, Bounds, Context, Global, Render, TaskExt, Window, WindowBounds,
    WindowDecorations, WindowHandle, WindowKind, WindowOptions, px, size,
};

use crate::{
    core::settings::{HistoryGeometry, Settings},
    platform::{
        focus::ExternalApplication,
        window_placement::{HistoryPlacement, enable_history_resize},
    },
};

#[cfg(target_os = "macos")]
use crate::platform::focus::composition_input_source;
use crate::ui::{
    about::AboutView,
    history::{
        HistoryPanel,
        geometry::{self, MIN_LIST_WIDTH, popup_width},
    },
    settings::SettingsView,
};

use super::{HISTORY_WINDOW_MOVABLE, WindowId};

struct WindowSession {
    history_requests: HistoryRequests,
    opening_settings: bool,
    opening_about: bool,
}

impl Global for WindowSession {}

/// An asynchronous placement request must not open history after a newer
/// operation, such as opening Settings, has canceled it.
#[derive(Default)]
struct HistoryRequests {
    next_id: u64,
    pending: Option<u64>,
}

impl HistoryRequests {
    fn begin(&mut self) -> Option<u64> {
        if self.pending.is_some() {
            return None;
        }
        self.next_id += 1;
        self.pending = Some(self.next_id);
        self.pending
    }

    fn is_pending(&self, request: u64) -> bool {
        self.pending == Some(request)
    }

    fn finish(&mut self, request: u64) {
        if self.is_pending(request) {
            self.cancel();
        }
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

pub(in crate::ui) fn initialize(cx: &mut App) {
    cx.set_global(WindowSession {
        history_requests: HistoryRequests::default(),
        opening_settings: false,
        opening_about: false,
    });
    #[cfg(target_os = "macos")]
    cx.on_keyboard_layout_change(|cx| {
        if composition_input_source()
            && let Some(history) = find_window::<HistoryPanel>(cx)
        {
            let _ = history.update(cx, |panel, window, cx| {
                if window.is_window_active() {
                    cx.activate(true);
                    panel.focus_search(window, cx);
                    window.activate_window();
                }
            });
        }
    })
    .detach();
}

pub(crate) fn show_history(cx: &mut App) {
    if let Some(history) = find_window::<HistoryPanel>(cx)
        && history
            .update(cx, |panel, window, cx| {
                if !window.is_window_active() {
                    return false;
                }
                panel.focus_search(window, cx);
                true
            })
            .unwrap_or(false)
    {
        return;
    }

    let Some(request) = cx.global_mut::<WindowSession>().history_requests.begin() else {
        return;
    };
    let previous_app = ExternalApplication::capture_foreground();
    cx.spawn(async move |cx| {
        let position = HistoryPlacement::capture(cx).await;
        let opening = cx.update(|cx| open_history(request, position, previous_app, cx));
        let result = match opening {
            Some(opening) => opening.await.map(|_| ()),
            None => Ok(()),
        };
        cx.update(|cx| {
            cx.global_mut::<WindowSession>()
                .history_requests
                .finish(request)
        });
        result
    })
    .detach_and_log_err(cx);
}

fn open_history(
    request: u64,
    position: HistoryPlacement,
    previous_app: Option<ExternalApplication>,
    cx: &mut App,
) -> Option<gpui::Task<gpui::Result<WindowHandle<HistoryPanel>>>> {
    if !cx
        .global::<WindowSession>()
        .history_requests
        .is_pending(request)
    {
        return None;
    }
    #[cfg(target_os = "macos")]
    if let Some(active) = ExternalApplication::capture_foreground()
        && !previous_app
            .as_ref()
            .is_some_and(|original| original.is_same_app(&active))
    {
        return None;
    }

    if let Some(history) = find_window::<HistoryPanel>(cx) {
        let _ = history.update(cx, |panel, window, cx| {
            panel.reopen(&position, previous_app, window, cx);
        });
        activate_panel_application(cx);
        return None;
    }

    let geometry = geometry::current(cx);
    let bounds = Bounds::centered(
        None,
        size(
            popup_width(geometry, cx.global::<Settings>().show_history_preview),
            px(geometry.height as f32),
        ),
        cx,
    );

    Some(cx.open_window(
        WindowOptions {
            titlebar: cfg!(target_os = "linux").then(|| gpui::TitlebarOptions {
                title: Some(WindowId::History.title().into()),
                ..Default::default()
            }),
            kind: if cfg!(target_os = "macos") {
                WindowKind::PopUp
            } else {
                WindowKind::Normal
            },
            focus: false,
            show: !cfg!(target_os = "macos"),
            is_movable: HISTORY_WINDOW_MOVABLE,
            app_owns_titlebar_drag: cfg!(target_os = "macos"),
            is_resizable: true,
            window_decorations: Some(if cfg!(target_os = "linux") {
                WindowDecorations::Server
            } else {
                WindowDecorations::Client
            }),
            #[cfg(target_os = "linux")]
            app_id: Some(crate::platform::desktop::APP_ID.to_owned()),
            #[cfg(target_os = "linux")]
            icon: crate::platform::desktop::window_icon(),
            window_min_size: Some(size(
                px(MIN_LIST_WIDTH),
                px(HistoryGeometry::MIN_HEIGHT as f32),
            )),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |window, cx| {
            if !cx
                .global::<WindowSession>()
                .history_requests
                .is_pending(request)
            {
                window.remove_window();
            } else {
                crate::platform::desktop::configure_window(window, cx);
                enable_history_resize(window);
                position.apply(window);
                crate::platform::desktop::activate_history_window(window, cx);
                activate_panel_application(cx);
            }
            cx.new(|cx| HistoryPanel::new(previous_app, window, cx))
        },
    ))
}

fn activate_panel_application(cx: &mut App) {
    #[cfg(not(target_os = "macos"))]
    cx.activate(true);
    // Input methods may need a foreground AppKit text context to compose.
    #[cfg(target_os = "macos")]
    if composition_input_source() {
        cx.activate(true);
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn quit_from_shortcut(cx: &mut App) {
    if let Some(history) = find_window::<HistoryPanel>(cx)
        && history
            .update(cx, |panel, _, cx| panel.quit_shortcut_fallback(cx))
            .is_ok()
    {
        return;
    }
    cx.quit();
}

#[cfg(target_os = "macos")]
pub(crate) fn dismiss_history_on_app_switch(active: &ExternalApplication, cx: &mut App) {
    if let Some(history) = find_window::<HistoryPanel>(cx) {
        let _ = history.update(cx, |panel, window, _| {
            if !panel.is_opened_from(active) {
                window.remove_window();
            }
        });
    }
}

pub(super) fn show_settings(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(730.), px(456.)), cx);
    show_auxiliary(
        WindowId::Settings,
        |session| &mut session.opening_settings,
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(630.), px(354.))),
            ..Default::default()
        },
        SettingsView::new,
        cx,
    );
}

pub(super) fn show_about(cx: &mut App) {
    let height = if cfg!(target_os = "linux") {
        208.
    } else {
        172.
    };
    let bounds = Bounds::centered(None, size(px(362.), px(height)), cx);
    show_auxiliary(
        WindowId::About,
        |session| &mut session.opening_about,
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            ..Default::default()
        },
        AboutView::new,
        cx,
    );
}

fn show_auxiliary<View: Render + 'static>(
    id: WindowId,
    opening: fn(&mut WindowSession) -> &mut bool,
    options: WindowOptions,
    create: fn(&mut Window, &mut Context<View>) -> View,
    cx: &mut App,
) {
    cx.global_mut::<WindowSession>().history_requests.cancel();
    if let Some(history) = find_window::<HistoryPanel>(cx) {
        let _ = history.update(cx, |_, window, _| window.remove_window());
    }
    if let Some(window) = find_window::<View>(cx) {
        let _ = window.update(cx, |_, window, _| window.activate_window());
        cx.activate(true);
        return;
    }

    let pending = opening(cx.global_mut::<WindowSession>());
    if *pending {
        return;
    }
    *pending = true;
    let window = cx.open_window(
        WindowOptions {
            #[cfg(target_os = "linux")]
            app_id: Some(crate::platform::desktop::APP_ID.to_owned()),
            #[cfg(target_os = "linux")]
            icon: crate::platform::desktop::window_icon(),
            ..options
        },
        move |window, cx| {
            window.set_window_title(id.title());
            crate::platform::desktop::configure_window(window, cx);
            cx.new(|cx| create(window, cx))
        },
    );
    cx.spawn(async move |cx| {
        let result = window.await.map(|_| ());
        cx.update(|cx| *opening(cx.global_mut::<WindowSession>()) = false);
        result
    })
    .detach_and_log_err(cx);
    cx.activate(true);
}

fn find_window<View: 'static>(cx: &App) -> Option<WindowHandle<View>> {
    cx.windows()
        .into_iter()
        .find_map(|window| window.downcast())
}

#[cfg(test)]
mod tests {
    use super::HistoryRequests;

    #[test]
    fn canceled_history_request_cannot_finish_a_new_request() {
        let mut requests = HistoryRequests::default();
        let first = requests.begin().unwrap();
        assert!(requests.begin().is_none());

        requests.cancel();
        let replacement = requests.begin().unwrap();
        requests.finish(first);

        assert!(!requests.is_pending(first));
        assert!(requests.is_pending(replacement));
    }
}
