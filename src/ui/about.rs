use std::sync::Arc;

use gpui::{Context, FocusHandle, IntoElement, Render, Window, div, img, prelude::*, px};

use crate::core::updates::{CURRENT_VERSION, RELEASES_URL};

use super::{
    components::button,
    shortcuts::CloseWindow,
    theme::{self, Palette, observe_system_appearance},
    updates::{self, UpdateStatus},
};

pub(super) struct AboutView {
    icon: Arc<gpui::Image>,
    focus: FocusHandle,
}

impl AboutView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_system_appearance(window, cx);
        cx.observe_global::<UpdateStatus>(|_, cx| cx.notify())
            .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            icon: Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/assets/clipo-icon.png"
                ))
                .to_vec(),
            )),
            focus,
        }
    }
}

impl Render for AboutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::resolve(theme::appearance(window, cx));
        let status = cx.global::<UpdateStatus>();
        let action = status.action();
        let can_check = status.can_check();

        let about = div()
            .key_context("ClipoAbout")
            .track_focus(&self.focus)
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "escape" {
                    window.remove_window();
                    cx.stop_propagation();
                }
            })
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_4()
            .bg(colors.surface)
            .text_color(colors.text)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(img(self.icon.clone()).size(px(52.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .line_height(px(25.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Clipo"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(colors.muted)
                                    .child(format!("Version {CURRENT_VERSION}")),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(colors.muted)
                    .child(status.description()),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap_2()
                    .text_size(px(12.))
                    .child(
                        button("about-check-updates", "Check for Updates", false, colors)
                            .when(!can_check, |button| button.text_color(colors.muted))
                            .when(can_check, |button| {
                                button.on_click(|_, _, cx| updates::check(cx))
                            }),
                    )
                    .when_some(action, |row, (label, action)| {
                        row.child(
                            button("about-update-action", label, true, colors)
                                .on_click(move |_, _, cx| action(cx)),
                        )
                    })
                    .child(
                        button("github-releases", "GitHub Releases", false, colors)
                            .text_color(colors.muted)
                            .on_click(|_, _, cx| cx.open_url(RELEASES_URL)),
                    ),
            );
        #[cfg(target_os = "linux")]
        let about = super::linux_window::frame(window, "About Clipo", false, colors, about);
        about
    }
}
