use std::time::Duration;

use gpui::{
    App, AppContext, Bounds, Global, Task, TaskExt, WindowBounds, WindowDecorations, WindowHandle,
    WindowKind, WindowOptions, px, size,
};

use crate::{
    core::{
        history::HistoryService,
        settings::{HistoryGeometry, Settings},
    },
    platform::{
        focus::ExternalApplication,
        window_placement::{HistoryPlacement, enable_history_resize},
    },
};

use super::{
    about::AboutView,
    history::{
        HistoryPanel,
        geometry::{MIN_LIST_WIDTH, popup_width},
    },
    settings::SettingsView,
    updates,
};
#[cfg(target_os = "macos")]
use crate::platform::focus::composition_input_source;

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

struct HistoryLayout {
    geometry: HistoryGeometry,
    save_task: Option<Task<()>>,
}

impl Global for HistoryLayout {}

pub(super) fn history_geometry(cx: &App) -> HistoryGeometry {
    cx.global::<HistoryLayout>().geometry
}

pub(super) fn update_history_geometry(cx: &mut App, geometry: HistoryGeometry) {
    if geometry == history_geometry(cx) {
        return;
    }
    let save_task = cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
        cx.update(save_history_geometry);
    });
    let layout = cx.global_mut::<HistoryLayout>();
    layout.geometry = geometry;
    layout.save_task = Some(save_task);
}

pub(super) fn save_history_geometry(cx: &mut App) {
    let geometry = history_geometry(cx);
    if geometry != cx.global::<Settings>().history_geometry {
        cx.global_mut::<Settings>().history_geometry = geometry;
    }
}

pub(super) fn initialize(cx: &mut App) {
    cx.set_global(WindowSession {
        history_requests: HistoryRequests::default(),
        opening_settings: false,
        opening_about: false,
    });
    cx.set_global(HistoryLayout {
        geometry: cx.global::<Settings>().history_geometry,
        save_task: None,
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

    let geometry = history_geometry(cx);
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
                title: Some("Clipboard History".into()),
                ..Default::default()
            }),
            kind: if cfg!(target_os = "macos") {
                WindowKind::PopUp
            } else {
                WindowKind::Normal
            },
            focus: false,
            show: !cfg!(target_os = "macos"),
            is_movable: false,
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
            #[cfg(target_os = "linux")]
            app_id: Some(crate::platform::desktop::APP_ID.to_owned()),
            #[cfg(target_os = "linux")]
            icon: crate::platform::desktop::window_icon(),
            ..Default::default()
        },
        |window, cx| {
            window.set_window_title("Clipo Settings");
            crate::platform::desktop::configure_window(window, cx);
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

pub(crate) fn check_for_updates(cx: &mut App) {
    updates::check(cx);
    super::show_about(cx);
}

pub(crate) fn open_update_from_tray(cx: &mut App) {
    if !updates::restart_if_ready(cx) {
        check_for_updates(cx);
    }
}

pub(crate) fn show_about(cx: &mut App) {
    cx.global_mut::<WindowSession>().history_requests.cancel();
    if let Some(history) = find_window::<HistoryPanel>(cx) {
        let _ = history.update(cx, |_, window, _| window.remove_window());
    }
    if let Some(about) = find_window::<AboutView>(cx) {
        let _ = about.update(cx, |_, window, _| window.activate_window());
        cx.activate(true);
        return;
    }
    let session = cx.global_mut::<WindowSession>();
    if session.opening_about {
        return;
    }
    session.opening_about = true;

    let height = if cfg!(target_os = "linux") {
        208.
    } else {
        172.
    };
    let bounds = Bounds::centered(None, size(px(362.), px(height)), cx);
    let opening = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            #[cfg(target_os = "linux")]
            app_id: Some(crate::platform::desktop::APP_ID.to_owned()),
            #[cfg(target_os = "linux")]
            icon: crate::platform::desktop::window_icon(),
            ..Default::default()
        },
        |window, cx| {
            window.set_window_title("About Clipo");
            crate::platform::desktop::configure_window(window, cx);
            cx.new(|cx| AboutView::new(window, cx))
        },
    );
    cx.spawn(async move |cx| {
        let result = opening.await.map(|_| ());
        cx.update(|cx| cx.global_mut::<WindowSession>().opening_about = false);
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
