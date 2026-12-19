use super::{HistoryService, Palette, Settings, SettingsView, accent, group, note, section};
use crate::core::settings::MIB;
use gpui::{Context, Div, div, prelude::*, px};

impl SettingsView {
    pub(super) fn storage(
        &self,
        settings: &Settings,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let snapshot = cx.global::<HistoryService>().snapshot();
        let used = snapshot.saved.bytes as f64 / MIB as f64;
        let buffered = snapshot.buffered as f64 / MIB as f64;
        let staged = snapshot.staged as f64 / MIB as f64;
        let usage = format!("{} items  ·  {:.2} MiB saved", snapshot.saved.count, used);
        let progress = gpui::relative((used / settings.storage_mib as f64).min(1.) as f32);
        let bar = div()
            .flex()
            .flex_col()
            .gap_2()
            .mb_3()
            .child(
                div()
                    .text_color(colors.muted)
                    .text_size(px(12.))
                    .child(usage),
            )
            .child(
                div()
                    .w_full()
                    .h(px(5.))
                    .rounded_full()
                    .bg(colors.border)
                    .child(div().h_full().rounded_full().w(progress).bg(accent(colors))),
            );
        let mut limits = group(colors);
        for (option, value) in [
            (Limit::Buffer, settings.buffer_mib),
            (Limit::Storage, settings.storage_mib),
            (Limit::Items, settings.max_entries),
        ] {
            let (name, help, values) = option.labels();

            let control =
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .text_size(px(12.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(colors.border)
                    .child(step(option, false, value > values[0], colors, cx))
                    .child(div().w(px(70.)).text_center().child(
                        if matches!(option, Limit::Items) {
                            value.to_string()
                        } else {
                            format!("{value} MiB")
                        },
                    ))
                    .child(step(
                        option,
                        true,
                        value < values[values.len() - 1],
                        colors,
                        cx,
                    ));
            limits = limits.child(section(name, help, colors).child(control));
        }
        div().child(bar).child(limits).child(note(
            format!("Pending data {buffered:.2} MiB   ·   Staged images {staged:.2} MiB"),
            colors,
        ))
    }
}

#[derive(Clone, Copy)]
enum Limit {
    Buffer,
    Storage,
    Items,
}

impl Limit {
    fn labels(self) -> (&'static str, &'static str, &'static [usize]) {
        match self {
            Self::Buffer => (
                "Write buffer",
                "Drop oldest queued copies when full.",
                &[1, 2, 4, 8, 16, 32, 64],
            ),
            Self::Storage => (
                "Saved content",
                "Limit text, image and file reference data.",
                &[1, 4, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096],
            ),
            Self::Items => (
                "History length",
                "Maximum number of saved copies.",
                &[
                    1, 10, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000,
                ],
            ),
        }
    }
    fn value(self, settings: &mut Settings) -> &mut usize {
        match self {
            Self::Buffer => &mut settings.buffer_mib,
            Self::Storage => &mut settings.storage_mib,
            Self::Items => &mut settings.max_entries,
        }
    }
}

fn step(
    limit: Limit,
    increase: bool,
    enabled: bool,
    colors: Palette,
    cx: &mut Context<SettingsView>,
) -> gpui::Stateful<Div> {
    let (id, _, values) = limit.labels();
    div()
        .id((id, increase as usize))
        .flex_none()
        .px_2()
        .py_1()
        .text_color(if enabled { colors.text } else { colors.border })
        .when(enabled, |button| {
            button
                .cursor_pointer()
                .hover(move |style| style.bg(colors.hover))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let current = limit.value(cx.global_mut::<Settings>());
                    let next = if increase {
                        values.iter().find(|&&n| n > *current)
                    } else {
                        values.iter().rev().find(|&&n| n < *current)
                    };
                    if let Some(&next) = next {
                        *current = next;
                    }
                    cx.notify();
                }))
        })
        .child(if increase { "+" } else { "−" })
}
