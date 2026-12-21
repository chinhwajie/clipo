use super::{HistoryService, Palette, Settings, SettingsView, accent, group, note, section};
use crate::{
    core::settings::{MIB, StorageLimit},
    ui::settings::preferences::storage_title,
};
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
        for limit in StorageLimit::ALL {
            let value = limit.get(settings);
            let name = storage_title(limit);
            let help = match limit {
                StorageLimit::Buffer => "Drop oldest queued copies when full.",
                StorageLimit::SavedContent => "Limit text, image and file reference data.",
                StorageLimit::Entries => "Maximum number of saved copies.",
            };

            let control = div()
                .flex()
                .flex_none()
                .items_center()
                .text_size(px(12.))
                .rounded(px(5.))
                .border_1()
                .border_color(colors.border)
                .child(step(limit, false, value > StorageLimit::MIN, colors, cx))
                .child(div().w(px(70.)).text_center().child(
                    if matches!(limit, StorageLimit::Entries) {
                        value.to_string()
                    } else {
                        format!("{value} MiB")
                    },
                ))
                .child(step(limit, true, value < limit.max(), colors, cx));
            limits = limits.child(section(name, help, colors).child(control));
        }
        div().child(bar).child(limits).child(note(
            format!("Pending data {buffered:.2} MiB   ·   Staged images {staged:.2} MiB"),
            colors,
        ))
    }
}

fn presets(limit: StorageLimit) -> impl DoubleEndedIterator<Item = usize> {
    let intermediate: &[usize] = match limit {
        StorageLimit::Buffer => &[2, 4, 8, 16, 32],
        StorageLimit::SavedContent => &[4, 16, 32, 64, 128, 256, 512, 1024, 2048],
        StorageLimit::Entries => &[10, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000],
    };
    std::iter::once(StorageLimit::MIN)
        .chain(intermediate.iter().copied())
        .chain(std::iter::once(limit.max()))
}

fn step(
    limit: StorageLimit,
    increase: bool,
    enabled: bool,
    colors: Palette,
    cx: &mut Context<SettingsView>,
) -> gpui::Stateful<Div> {
    let id = storage_title(limit);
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
                    let current = limit.get(cx.global::<Settings>());
                    let next = if increase {
                        presets(limit).find(|&n| n > current)
                    } else {
                        presets(limit).rev().find(|&n| n < current)
                    };
                    if let Some(next) = next {
                        limit.set(cx.global_mut::<Settings>(), next);
                    }
                    cx.notify();
                }))
        })
        .child(if increase { "+" } else { "−" })
}
