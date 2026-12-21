use gpui::{Context, Div, prelude::*};

use crate::ui::updates::{UpdateStatus, gpui::buttons};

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
        let controls = buttons(status, colors, "Check Now").flex_none();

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
            .child(section("Check for Updates", description, colors).child(controls))
    }
}
