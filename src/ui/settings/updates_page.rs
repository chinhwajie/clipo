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
        let download = status.download().map(str::to_owned);
        let checking = status.checking();

        group(colors)
            .child(
                section(
                    "Automatic update checks",
                    "Check GitHub Releases in the background. Installers open in your browser.",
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
                                .when(checking, |button| button.text_color(colors.muted))
                                .when(!checking, |button| {
                                    button.on_click(|_, _, cx| updates::check(cx))
                                }),
                        )
                        .when_some(download, |row, url| {
                            row.child(
                                button("settings-download-update", "Download", true, colors)
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            )
                        }),
                ),
            )
    }
}
