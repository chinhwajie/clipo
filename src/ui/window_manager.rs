use gpui::{
    App, AppContext, Bounds, Global, Pixels, Size, TaskExt, WindowBounds, WindowDecorations,
    WindowHandle, WindowKind, WindowOptions, px, size,
};

use crate::{
    core::history::HistoryService,
    platform::{
        focus::ExternalApplication,
        window_placement::{HistoryPlacement, enable_history_resize},
    },
};

use super::{history::HistoryPanel, settings::SettingsView};
#[cfg(target_os = "macos")]
use crate::platform::focus::composition_input_source;

struct WindowSession {
    history_requests: HistoryRequests,
    opening_settings: bool,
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

pub(super) struct HistoryLayout {
    pub window_size: Size<Pixels>,
    pub left_fraction: f32,
}

impl Default for HistoryLayout {
    fn default() -> Self {
        Self {
            window_size: size(px(640.), px(460.)),
            left_fraction: 0.61,
        }
    }
}

impl Global for HistoryLayout {}

pub(super) fn initialize(cx: &mut App) {
    cx.set_global(WindowSession {
        history_requests: HistoryRequests::default(),
        opening_settings: false,
    });
    cx.set_global(HistoryLayout::default());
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
    cx.global::<HistoryService>().check_now();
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

    let bounds = Bounds::centered(None, cx.global::<HistoryLayout>().window_size, cx);

    Some(cx.open_window(
        WindowOptions {
            titlebar: None,
            kind: if cfg!(target_os = "macos") {
                WindowKind::PopUp
            } else {
                WindowKind::Normal
            },
            focus: false,
            show: !cfg!(target_os = "macos"),
            is_movable: false,
            is_resizable: true,
            window_decorations: Some(WindowDecorations::Client),
            window_min_size: Some(size(px(360.), px(230.))),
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
                #[cfg(target_os = "windows")]
                crate::platform::desktop::apply_window_icon(window);
                enable_history_resize(window);
                position.apply(window);
                window.activate_window();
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
pub(crate) fn dismiss_history_on_app_switch(active: &ExternalApplication, cx: &mut App) {
    if let Some(history) = find_window::<HistoryPanel>(cx) {
        let _ = history.update(cx, |panel, window, _| {
            if !panel.is_opened_from(active) {
                window.remove_window();
            }
        });
    }
}

pub(crate) fn show_settings(cx: &mut App) {
    cx.global_mut::<WindowSession>().history_requests.cancel();
    if let Some(history) = find_window::<HistoryPanel>(cx) {
        let _ = history.update(cx, |_, window, _| window.remove_window());
    }
    if let Some(settings) = find_window::<SettingsView>(cx) {
        let _ = settings.update(cx, |_, window, _| window.activate_window());
        cx.activate(true);
        return;
    }

    let session = cx.global_mut::<WindowSession>();
    if session.opening_settings {
        return;
    }
    session.opening_settings = true;
    let bounds = Bounds::centered(None, size(px(730.), px(456.)), cx);
    let opening = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(630.), px(354.))),
            ..Default::default()
        },
        |window, cx| {
            #[cfg(target_os = "windows")]
            crate::platform::desktop::apply_window_icon(window);
            window.set_window_title("Clipo Settings");
            cx.new(|cx| SettingsView::new(window, cx))
        },
    );
    cx.spawn(async move |cx| {
        let result = opening.await.map(|_| ());
        cx.update(|cx| cx.global_mut::<WindowSession>().opening_settings = false);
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
