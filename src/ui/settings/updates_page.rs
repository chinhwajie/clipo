use gpui::{Context, Div, div, prelude::*};

use crate::ui::{
    components::button,
    updates::{self, UpdateStatus},
};

use super::{Palette, Settings, SettingsView, group, section, toggle};

impl SettingsView {
    pub(super) fn updates(
        &self,
        settings: &Settings,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let status = cx.global::<UpdateStatus>();
        let description = status.description();
        let action = status.action();
        let can_check = status.can_check();

        group(colors)
            .child(
                section(
                    "Automatic updates",
                    "Check for updates and download them in the background.",
                    colors,
                )
                .child(
                    toggle(
                        "automatic-update-checks",
                        settings.auto_check_updates,
                        colors,
                    )
                    .on_click(cx.listener(|_, _, _, cx| {
                        let settings = cx.global_mut::<Settings>();
                        settings.auto_check_updates = !settings.auto_check_updates;
                        cx.notify();
                    })),
                ),
            )
            .child(
                section("Check for Updates", description, colors).child(
                    div()
                        .flex()
                        .gap_2()
                        .flex_none()
                        .child(
                            button("settings-check-update", "Check Now", false, colors)
                                .when(!can_check, |button| button.text_color(colors.muted))
                                .when(can_check, |button| {
                                    button.on_click(|_, _, cx| updates::check(cx))
                                }),
                        )
                        .when_some(action, |row, (label, action)| {
                            row.child(
                                button("settings-update-action", label, true, colors)
                                    .on_click(move |_, _, cx| action(cx)),
                            )
                        }),
                ),
            )
    }
}
