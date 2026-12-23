use gpui::{
    Context, CursorStyle, Div, DragMoveEvent, IntoElement, Pixels, Render, SharedString, Stateful,
    Window, div, prelude::*, px, uniform_list,
};

use crate::core::history::EntryKind;

use super::{HISTORY_READ_FAILED, HistoryPanel};
#[cfg(not(target_os = "macos"))]
use crate::ui::components::button;
use crate::ui::theme::Palette;

use crate::ui::history::geometry::{self, DIVIDER_WIDTH, panes, split_for_width};
use crate::ui::history::timestamps::copy_time_labels;

const HISTORY_HEADER_CONTROL_SIZE: f32 = 28.;
pub(super) const HISTORY_ROW_HEIGHT: f32 = 25.;

struct DividerDrag;

impl Render for DividerDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_0()
    }
}

pub(super) fn window_drag_handle(colors: Palette) -> Div {
    let handle = div()
        .w(px(24.))
        .h(px(HISTORY_HEADER_CONTROL_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(3.))
        .rounded(px(4.))
        .cursor(CursorStyle::OpenHand)
        .hover(move |handle| handle.bg(colors.hover))
        .children((0..2).map(|_| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children((0..3).map(|_| div().size(px(2.)).rounded_full().bg(colors.muted)))
        }));

    #[cfg(target_os = "windows")]
    let handle = handle.window_control_area(gpui::WindowControlArea::Drag);
    #[cfg(target_os = "macos")]
    let handle = handle.on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
        window.start_window_move();
    });
    handle
}

impl HistoryPanel {
    pub(super) fn render_history(
        &self,
        width: Pixels,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (list_width, preview_width) = if let Some(resize) = &self.preview_resize_pending {
            // Lay out both panes immediately. The viewport clips the right pane
            // until the native window has room to display it.
            let frame_width = if self.show_preview {
                resize.target_width
            } else {
                width
            };
            (
                resize.list_width,
                frame_width - resize.list_width - px(DIVIDER_WIDTH),
            )
        } else if self.show_preview {
            let (left, available) = panes(width, geometry::current(cx).split_permille);
            (left, available - left)
        } else {
            (width, px(0.))
        };
        let total = self.results.rows().len();
        #[cfg(target_os = "windows")]
        let shortcut_hint = shortcut_hint(colors);
        #[cfg(not(target_os = "windows"))]
        let shortcut_hint = "↑ ↓ Navigate  ·  ↵ Copy";
        let entity = cx.entity();
        let list_count = total + self.results.page_starts().len();
        let list = uniform_list("history", list_count, move |range, window, cx| {
            let view = entity.read(cx);
            if range.end == list_count
                && view.results.more()
                && !view.results.searching()
                && view.message != Some(HISTORY_READ_FAILED)
            {
                let entity = entity.downgrade();
                let before = view.results.rows().last().map(|entry| entry.copy_order);
                window.on_next_frame(move |_, cx| {
                    let _ = entity.update(cx, |view, cx| {
                        if view.results.rows().last().map(|entry| entry.copy_order) == before
                            && view.message != Some(HISTORY_READ_FAILED)
                        {
                            view.load_next_page(None, cx);
                        }
                    });
                });
            }
            let mut headers = view
                .results
                .page_starts()
                .iter()
                .enumerate()
                .map(|(page, &start)| (start + page, page + 1))
                .peekable();
            let mut preceding_headers = 0;
            range
                .filter_map(|index| {
                    while headers.peek().is_some_and(|&(header, _)| header < index) {
                        headers.next();
                        preceding_headers += 1;
                    }
                    if let Some(&(header, page)) = headers.peek()
                        && header == index
                    {
                        return Some(
                            div()
                                .id(("history-page", page))
                                .h(px(HISTORY_ROW_HEIGHT))
                                .px_2()
                                .flex()
                                .items_center()
                                .text_size(px(10.))
                                .text_color(colors.muted)
                                .child(format!("Page {page}")),
                        );
                    }
                    let index = index - preceding_headers;
                    let entry = view.results.rows().get(index)?;
                    let id = entry.id;
                    let (_, icon) = kind_display(entry.kind);
                    let selected = view.results.selected_index() == Some(index);
                    let thumbnail = if selected { view.image.clone() } else { None };
                    let entity = entity.downgrade();
                    Some(
                        div()
                            .id(("history-row", id.0))
                            .h(px(HISTORY_ROW_HEIGHT))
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
                                    if view.results.select(index, id) {
                                        view.page_arrival = None;
                                        view.message = None;
                                        view.update_preview(cx);
                                        cx.notify();
                                    }
                                });
                            })
                            .child(
                                div()
                                    .size(px(17.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(2.))
                                    .bg(colors.inset)
                                    .text_size(px(11.))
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
                                        .text_size(px(11.))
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

        #[cfg(target_os = "macos")]
        let confirming_quit = self.quit_confirmation.is_some();
        #[cfg(not(target_os = "macos"))]
        let confirming_quit = false;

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
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w(list_width)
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
                                        .child(if self.results.searching() {
                                            "Searching…"
                                        } else if self.results.query().is_empty() {
                                            "Copy something to get started"
                                        } else {
                                            "No matching items"
                                        }),
                                )
                            }),
                    )
                    .when(preview_width > px(0.), |row| {
                        row.child(self.divider(colors, cx))
                            .child(self.preview(preview_width, colors))
                    }),
            )
            .child(
                div()
                    .h(px(24.))
                    .px_2()
                    .flex_none()
                    .flex()
                    .justify_between()
                    .items_center()
                    .border_t_1()
                    .border_color(colors.border)
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(div().min_w_0().truncate().child(if confirming_quit {
                        "Hold ⌘Q to quit…".to_owned()
                    } else if self.copying {
                        "Copying…".to_owned()
                    } else if let Some(message) = self.message.or(self.warning) {
                        message.to_owned()
                    } else if self.pending > 0 {
                        format!("Saving {}…", self.pending)
                    } else if self.results.searching() && self.results.more() {
                        "Loading more…".to_owned()
                    } else if self.results.searching() {
                        "Searching…".to_owned()
                    } else if total == 1 {
                        "1 item".into()
                    } else {
                        format!(
                            "{total} items{}",
                            if self.results.more() {
                                " · more available"
                            } else {
                                ""
                            }
                        )
                    }))
                    .child(shortcut_hint),
            )
    }

    #[cfg(target_os = "macos")]
    pub(super) fn search_bar(&self, _: Palette, _: &mut Context<Self>) -> Div {
        div().flex_1().min_w_0().child(self.search.clone())
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(super) fn search_bar(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let row = div().flex_1().min_w_0().flex().items_center().gap_2();
        #[cfg(target_os = "linux")]
        let row = row
            .h(px(26.))
            .px_2()
            .rounded(px(2.))
            .bg(colors.inset)
            .border_1()
            .border_color(colors.border)
            .child(div().flex_none().text_color(colors.muted).child("⌕"));
        #[cfg(target_os = "windows")]
        let row = row.h(px(HISTORY_HEADER_CONTROL_SIZE));
        let field = div().flex_1().min_w_0();
        #[cfg(target_os = "windows")]
        let field = field
            .h_full()
            .flex()
            .items_center()
            .gap(px(5.))
            .px_2()
            .rounded(px(4.))
            .bg(colors.inset)
            .border_1()
            .border_color(colors.border)
            .child(search_icon(colors.muted));
        row.child(field.child(self.search.clone()))
            .when(!self.results.query().is_empty(), |row| {
                let clear = button("clear-query", "Clear", false, colors)
                    .text_xs()
                    .py_0()
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.search.update(cx, |field, cx| {
                            field.clear(window, cx);
                            field.focus(window, cx);
                        });
                    }));
                #[cfg(target_os = "windows")]
                let clear = clear.h_full().flex().items_center().rounded(px(4.));
                row.child(clear)
            })
    }

    pub(super) fn preview_toggle(&self, colors: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let visible = self.show_preview;
        div()
            .id("toggle-history-preview")
            .aria_label(if visible {
                "Hide preview"
            } else {
                "Show preview"
            })
            .size(px(HISTORY_HEADER_CONTROL_SIZE))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |button| button.bg(colors.hover))
            .child(preview_icon(
                visible,
                if visible { colors.text } else { colors.muted },
            ))
            .on_click(cx.listener(|view, _, window, cx| {
                view.set_preview_preference(!view.show_preview, window, cx);
                view.focus_search(window, cx);
            }))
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
                    let mut geometry = geometry::current(cx);
                    geometry.split_permille =
                        split_for_width(width, event.event.position.x - px(DIVIDER_WIDTH / 2.));
                    geometry::update(cx, geometry);
                    cx.notify();
                }),
            )
            .child(div().w(px(1.)).h_full().bg(colors.border))
    }

    fn preview(&self, width: Pixels, colors: Palette) -> Div {
        let selected = self.results.selected();
        let (content, metadata) = if let Some(entry) = selected {
            let (label, _) = kind_display(entry.kind);
            let content = div()
                .id("preview-content")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .overflow_x_hidden()
                .line_height(px(16.))
                .when_some(self.image.clone(), |pane, image| {
                    pane.child(
                        gpui::img(image)
                            .w_full()
                            .h(px(186.))
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                })
                .when(self.preview_job.is_none(), |pane| {
                    pane.child(SharedString::from(entry.preview.clone())).when(
                        entry.preview_truncated,
                        |preview| {
                            preview.child(div().text_color(colors.muted).child("Preview shortened"))
                        },
                    )
                });
            (
                content.into_any_element(),
                Some(format!("{} · {}", label, size_label(entry.byte_count))),
            )
        } else {
            (
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors.muted)
                    .child("Select an item")
                    .into_any_element(),
                None,
            )
        };

        div()
            .w(width)
            .flex_none()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(colors.surface)
            .child(content)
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
                    .text_size(px(11.))
                    .text_color(colors.muted)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when_some(metadata, |label, metadata| label.child(metadata)),
                    )
                    .child(div().flex_none().child("Preview")),
            )
            .when_some(selected, |pane, entry| {
                pane.child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(colors.muted)
                        .children(copy_time_labels(entry).map(|label| div().child(label))),
                )
            })
    }
}

#[cfg(target_os = "windows")]
fn search_icon(color: gpui::Rgba) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x, y| bounds.origin + gpui::point(px(x), px(y));
            let mut path = gpui::PathBuilder::stroke(px(1.2));
            let radius = gpui::point(px(3.5), px(3.5));
            path.move_to(at(2., 5.5));
            path.arc_to(radius, px(0.), false, true, at(9., 5.5));
            path.arc_to(radius, px(0.), false, true, at(2., 5.5));
            path.close();
            path.move_to(at(8., 8.));
            path.line_to(at(11.5, 11.5));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(13.))
    .flex_none()
}

#[cfg(target_os = "windows")]
fn shortcut_hint(colors: Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .child("↑ ↓ Navigate  ·")
        .child(return_icon(colors.muted))
        .child("Copy")
}

#[cfg(target_os = "windows")]
fn return_icon(color: gpui::Rgba) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            use gpui::{LineCap, LineJoin, PathBuilder, PathStyle, StrokeOptions, point};

            let at = |x, y| bounds.origin + point(px(x), px(y));
            let mut path =
                PathBuilder::stroke(px(1.2)).with_style(PathStyle::Stroke(StrokeOptions {
                    line_width: 1.2,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                }));
            path.move_to(at(10., 2.));
            path.line_to(at(10., 5.5));
            path.curve_to(at(8., 7.5), at(10., 7.5));
            path.line_to(at(2., 7.5));
            path.move_to(at(4.5, 5.));
            path.line_to(at(2., 7.5));
            path.line_to(at(4.5, 10.));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(12.))
    .flex_none()
}

fn preview_icon(visible: bool, color: gpui::Rgba) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let at = |x, y| bounds.origin + gpui::point(px(x), px(y));
            let mut path = gpui::PathBuilder::stroke(px(1.3));
            path.move_to(at(4., 3.));
            path.line_to(at(14., 3.));
            path.curve_to(at(16., 5.), at(16., 3.));
            path.line_to(at(16., 13.));
            path.curve_to(at(14., 15.), at(16., 15.));
            path.line_to(at(4., 15.));
            path.curve_to(at(2., 13.), at(2., 15.));
            path.line_to(at(2., 5.));
            path.curve_to(at(4., 3.), at(2., 3.));
            path.close();
            if visible {
                path.move_to(at(11., 3.));
                path.line_to(at(11., 15.));
            } else {
                path.move_to(at(10.5, 6.5));
                path.line_to(at(13., 9.));
                path.line_to(at(10.5, 11.5));
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(18.))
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
