use gpui::{
    Context, CursorStyle, Div, DragMoveEvent, IntoElement, Pixels, Render, SharedString, Stateful,
    Window, div, prelude::*, px, uniform_list,
};

use crate::core::history::EntryKind;

use super::HistoryPanel;
use crate::ui::{components::button, theme::Palette, window_manager::HistoryLayout};

const DIVIDER_WIDTH: f32 = 7.;

struct DividerDrag;

impl Render for DividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_0()
    }
}

fn divider_position(width: Pixels, fraction: f32) -> (Pixels, Pixels) {
    let available = (width - px(DIVIDER_WIDTH)).max(px(0.));
    let min_pane = px(128.).min(available * 0.5);
    (
        (available * fraction).clamp(min_pane, available - min_pane),
        available,
    )
}

impl HistoryPanel {
    pub(super) fn render_history(
        &self,
        width: Pixels,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (left, available) = divider_position(width, cx.global::<HistoryLayout>().left_fraction);
        let total = self.results.len();
        let entity = cx.entity();
        let list = uniform_list("history", total, move |range, _, cx| {
            let view = entity.read(cx);
            range
                .filter_map(|index| {
                    let id = view.results.entry_at(index)?;
                    let entry = view.rows.get(index)?;
                    let (_, icon) = kind_display(entry.kind);
                    let selected = view.results.selected_index() == Some(index);
                    let thumbnail = if selected { view.image.clone() } else { None };
                    let entity = entity.downgrade();
                    Some(
                        div()
                            .id(("history-row", id.0))
                            .h(px(29.))
                            .w_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .rounded(px(2.))
                            .cursor_pointer()
                            .hover(move |row| {
                                row.bg(if selected {
                                    colors.selection
                                } else {
                                    colors.hover
                                })
                            })
                            .when(selected, |row| row.bg(colors.selection))
                            .on_click(move |_, _, cx| {
                                let _ = entity.update(cx, |view, cx| {
                                    if view.results.select_entry(index, id) {
                                        view.message = None;
                                        view.update_preview(cx);
                                        cx.notify();
                                    }
                                });
                            })
                            .child(
                                div()
                                    .size(px(19.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(2.))
                                    .bg(colors.inset)
                                    .text_xs()
                                    .text_color(colors.muted)
                                    .when(thumbnail.is_none(), |cell| cell.child(icon))
                                    .when_some(thumbnail, |cell, img| {
                                        cell.child(
                                            gpui::img(img)
                                                .size_full()
                                                .object_fit(gpui::ObjectFit::Contain),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(SharedString::from(entry.row_preview.clone())),
                            )
                            .when(entry.kind == EntryKind::Image, |row| {
                                row.child(
                                    div()
                                        .flex_none()
                                        .text_xs()
                                        .text_color(colors.muted)
                                        .child(size_label(entry.byte_count)),
                                )
                            }),
                    )
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .flex_1()
        .min_h_0()
        .w_full();

        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .p_1()
                            .when(self.checking, |pane| {
                                pane.child(
                                    div()
                                        .p_1()
                                        .text_color(colors.muted)
                                        .child("Reading clipboard…"),
                                )
                            })
                            .when(total > 0, |pane| pane.child(list))
                            .when(total == 0, |pane| {
                                pane.child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_color(colors.muted)
                                        .child(if self.searching {
                                            "Searching…"
                                        } else if self.results.query().is_empty() {
                                            "Copy something to get started"
                                        } else {
                                            "No matching items"
                                        }),
                                )
                            }),
                    )
                    .child(self.divider(colors, cx))
                    .child(self.preview(available - left, colors)),
            )
            .child(
                div()
                    .h(px(27.))
                    .px_2()
                    .flex_none()
                    .flex()
                    .justify_between()
                    .items_center()
                    .border_t_1()
                    .border_color(colors.border)
                    .text_xs()
                    .text_color(colors.muted)
                    .child(div().min_w_0().truncate().child(if self.copying {
                        "Copying…".to_owned()
                    } else if let Some(message) = self.message.or(self.warning) {
                        message.to_owned()
                    } else if self.pending > 0 {
                        format!("Saving {}…", self.pending)
                    } else if self.searching {
                        "Searching…".to_owned()
                    } else if total == 1 {
                        "1 item".into()
                    } else {
                        format!(
                            "{total} items{}",
                            if self.more { " · more available" } else { "" }
                        )
                    }))
                    .when(!self.anchors.is_empty(), |bar| {
                        bar.child(
                            button("newer", "‹ Newer", false, colors).on_click(
                                cx.listener(|view, _, _, cx| view.change_page(false, cx)),
                            ),
                        )
                    })
                    .when(self.more, |bar| {
                        bar.child(
                            button("older", "Older ›", false, colors)
                                .on_click(cx.listener(|view, _, _, cx| view.change_page(true, cx))),
                        )
                    })
                    .child("↑ ↓ Navigate  ·  ↵ Copy"),
            )
    }

    #[cfg(target_os = "macos")]
    pub(super) fn search_bar(&self, _: Palette, _: &mut Context<Self>) -> Div {
        div().flex_1().min_w_0().child(self.search.clone())
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(super) fn search_bar(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let row = div()
            .h(px(28.))
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2();
        #[cfg(target_os = "linux")]
        let row = row
            .px_2()
            .rounded(px(2.))
            .bg(colors.inset)
            .border_1()
            .border_color(colors.border)
            .child(div().flex_none().text_color(colors.muted).child("⌕"));
        row.child(div().flex_1().min_w_0().child(self.search.clone()))
            .when(!self.results.query().is_empty(), |row| {
                row.child(
                    button("clear-query", "Clear", false, colors)
                        .text_xs()
                        .py_0()
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.search.update(cx, |field, cx| {
                                field.clear(window, cx);
                                field.focus(window, cx);
                            });
                        })),
                )
            })
    }

    fn divider(&self, colors: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("history-divider")
            .w(px(DIVIDER_WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .justify_center()
            .cursor(CursorStyle::ResizeColumn)
            .hover(move |divider| divider.bg(colors.hover))
            .on_drag(DividerDrag, |_, _, _, cx| cx.new(|_| DividerDrag))
            .on_drag_move(
                cx.listener(|_, event: &DragMoveEvent<DividerDrag>, window, cx| {
                    let width = window.viewport_size().width;
                    let available = width - px(DIVIDER_WIDTH);
                    if available <= px(0.) {
                        return;
                    }
                    let fraction =
                        (event.event.position.x.as_f32() - DIVIDER_WIDTH / 2.) / available.as_f32();
                    let (left, _) = divider_position(width, fraction);
                    cx.global_mut::<HistoryLayout>().left_fraction =
                        left.as_f32() / available.as_f32();
                    cx.notify();
                }),
            )
            .child(div().w(px(1.)).h_full().bg(colors.border))
    }

    fn preview(&self, width: Pixels, colors: Palette) -> Div {
        let mut pane = div()
            .w(width)
            .flex_none()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(colors.surface)
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Preview"),
            );

        if let Some(entry) = self.selected() {
            let (label, _) = kind_display(entry.kind);
            pane = pane
                .child(
                    div()
                        .id("preview-content")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .overflow_x_hidden()
                        .line_height(px(19.))
                        .when_some(self.image.clone(), |pane, image| {
                            pane.child(
                                gpui::img(image)
                                    .w_full()
                                    .h(px(186.))
                                    .object_fit(gpui::ObjectFit::Contain),
                            )
                        })
                        .child(SharedString::from(entry.preview.clone()))
                        .when(entry.preview_truncated, |preview| {
                            preview.child(div().text_color(colors.muted).child("Preview shortened"))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .gap_1()
                        .pt_1()
                        .border_t_1()
                        .border_color(colors.border)
                        .child(div().text_xs().text_color(colors.muted).child(format!(
                            "{} · {}",
                            label,
                            size_label(entry.byte_count)
                        ))),
                );
        } else {
            pane = pane.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.muted)
                    .child("Select an item"),
            );
        }
        pane
    }
}

fn kind_display(kind: EntryKind) -> (&'static str, &'static str) {
    match kind {
        EntryKind::Text => ("Text", "Aa"),
        EntryKind::Link => ("Link", "↗"),
        EntryKind::Image => ("Image", "▧"),
        EntryKind::Files => ("Files", "▤"),
    }
}

fn size_label(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1048576 => format!("{:.1} KiB", bytes as f64 / 1024.),
        _ => format!("{:.2} MiB", bytes as f64 / 1048576.),
    }
}
