use gpui::{Context, Div, prelude::*};

use super::{Palette, Settings, SettingsView, group, section, toggle};

impl SettingsView {
    pub(super) fn capture(
        &self,
        settings: &Settings,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut panel = group(colors);
        type Flag = fn(&mut Settings) -> &mut bool;
        let options: [(&str, &str, bool, Flag); 3] = [
            (
                "Text",
                "Plain text and links up to 1 MiB.",
                settings.save_text,
                |s| &mut s.save_text,
            ),
            (
                "Images",
                "Screenshots and copied images up to 64 MiB.",
                settings.save_images,
                |s| &mut s.save_images,
            ),
            (
                "Files",
                "Keep references to files and folders.",
                settings.save_files,
                |s| &mut s.save_files,
            ),
        ];
        for (label, help, value, flag) in options {
            panel = panel.child(section(label, help, colors).child(
                toggle(label, value, colors).on_click(cx.listener(move |_, _, _, cx| {
                    let option = flag(cx.global_mut::<Settings>());
                    *option = !*option;
                    cx.notify();
                })),
            ));
        }
        panel
    }
}
