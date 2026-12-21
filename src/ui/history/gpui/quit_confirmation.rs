use std::time::{Duration, Instant};

use gpui::{Context, Window};

use crate::{
    core::settings::Settings,
    platform::desktop::{QuitKeyEvent, QuitKeyMonitor},
};

use super::HistoryPanel;

const QUIT_HOLD_DURATION: Duration = Duration::from_millis(750);

impl HistoryPanel {
    pub(super) fn observe_quit_key(
        window: &Window,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Option<QuitKeyMonitor> {
        let (sender, receiver) = async_channel::unbounded();
        let monitor = QuitKeyMonitor::install(window, enabled, sender)?;
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(event) = receiver.recv().await {
                let result = view.update_in(cx, |view, window, cx| match event {
                    QuitKeyEvent::Pressed(instant) => view.start_quit_hold(instant, window, cx),
                    QuitKeyEvent::Released => view.clear_quit_hint(cx),
                });
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
        Some(monitor)
    }

    pub(in crate::ui) fn quit_shortcut_fallback(&mut self, cx: &mut Context<Self>) {
        if !cx.global::<Settings>().hold_to_quit {
            cx.quit();
        }
    }

    pub(super) fn set_quit_guard(&self, enabled: bool) {
        if let Some(key) = &self.quit_key {
            key.set_enabled(enabled);
        }
    }

    fn start_quit_hold(&mut self, pressed: Instant, window: &mut Window, cx: &mut Context<Self>) {
        self.quit_confirmation = Some(cx.spawn_in(window, async move |view, cx| {
            cx.background_executor()
                .timer(QUIT_HOLD_DURATION.saturating_sub(pressed.elapsed()))
                .await;
            let _ = view.update_in(cx, |view, window, cx| {
                if window.is_window_active()
                    && view
                        .quit_key
                        .as_ref()
                        .is_some_and(|key| key.is_held(pressed))
                {
                    cx.quit();
                } else {
                    view.clear_quit_hint(cx);
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn cancel_quit_hold(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = &self.quit_key {
            key.cancel();
        }
        self.clear_quit_hint(cx);
    }

    fn clear_quit_hint(&mut self, cx: &mut Context<Self>) {
        if self.quit_confirmation.take().is_some() {
            cx.notify();
        }
    }
}
