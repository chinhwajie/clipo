use gpui::{Context, Div, prelude::*};

use crate::ui::settings::preferences::CaptureKind;

use super::{Palette, Settings, SettingsView, group, section, toggle};

impl SettingsView {
    pub(super) fn capture(
        &self,
        settings: &Settings,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut panel = group(colors);
        for kind in CaptureKind::ALL {
            let (label, help) = match kind {
                CaptureKind::Text => ("Text", "Plain text and links up to 1 MiB."),
                CaptureKind::Images => ("Images", "Screenshots and copied images up to 64 MiB."),
                CaptureKind::Files => ("Files", "Keep references to files and folders."),
            };
            panel = panel.child(section(label, help, colors).child(
                toggle(label, kind.enabled(settings), colors).on_click(cx.listener(
                    move |_, _, _, cx| {
                        let enabled = kind.enabled(cx.global::<Settings>());
                        kind.set_enabled(cx.global_mut::<Settings>(), !enabled);
                        cx.notify();
                    },
                )),
            ));
        }
        panel
    }
}
