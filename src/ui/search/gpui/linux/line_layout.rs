use std::ops::Range;

use gpui::{
    Bounds, Context, CursorStyle, ElementInputHandler, IntoElement, MouseButton, Pixels, Point,
    Render, ShapedLine, SharedString, TextAlign, TextRun, UnderlineStyle, Window, canvas, div,
    fill, point, prelude::*, px, size,
};

use super::SearchField;

pub(super) struct SearchLineLayout {
    line: ShapedLine,
    origin: Point<Pixels>,
}

impl SearchLineLayout {
    fn x_at(&self, byte: usize) -> Pixels {
        self.origin.x + self.line.x_for_index(byte)
    }

    pub fn byte_at(&self, position: Point<Pixels>) -> usize {
        self.line.closest_index_for_x(position.x - self.origin.x)
    }

    pub fn range_bounds(&self, bytes: Range<usize>, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::from_corners(
            point(self.x_at(bytes.start), bounds.top()),
            point(self.x_at(bytes.end), bounds.bottom()),
        )
    }

    fn paint_selection(
        &self,
        selection: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let color = window.text_style().color;
        if selection.is_empty() {
            window.paint_quad(fill(
                Bounds::new(
                    point(self.x_at(selection.start), bounds.top() + px(3.)),
                    size(px(1.), px(14.)),
                ),
                color,
            ));
        } else {
            window.paint_quad(fill(
                self.range_bounds(selection, bounds),
                color.opacity(0.19),
            ));
        }
    }
}

impl Render for SearchField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = cx.entity();
        let focus = self.focus.clone();
        let empty = self.query().is_empty();
        let text = if empty {
            "Search history…".into()
        } else {
            SharedString::from(self.query().to_owned())
        };
        let caret = self.buffer.caret();
        let selection = self.buffer.selection();
        let marked = self.buffer.marked();

        div()
            .track_focus(&self.focus)
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .text_size(px(12.))
            .line_height(px(20.))
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::handle_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
            .child(
                canvas(
                    move |bounds, window, _| shape_line(text, empty, caret, marked, bounds, window),
                    move |bounds, layout, window, cx| {
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, input.clone()),
                            cx,
                        );
                        if focus.is_focused(window) {
                            layout.paint_selection(selection, bounds, window);
                        }
                        let _ = layout.line.paint(
                            layout.origin,
                            bounds.size.height,
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                        input.update(cx, |input, _| input.layout = Some(layout));
                    },
                )
                .w_full()
                .h(px(20.)),
            )
    }
}

fn shape_line(
    text: SharedString,
    placeholder: bool,
    caret: usize,
    marked: Option<Range<usize>>,
    bounds: Bounds<Pixels>,
    window: &Window,
) -> SearchLineLayout {
    let style = window.text_style();
    let color = if placeholder {
        style.color.opacity(0.64)
    } else {
        style.color
    };
    let run = TextRun {
        len: text.len(),
        font: style.font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let runs = match marked {
        Some(marked) => vec![
            TextRun {
                len: marked.start,
                ..run.clone()
            },
            TextRun {
                len: marked.len(),
                underline: Some(UnderlineStyle {
                    color: Some(color),
                    thickness: px(1.),
                    wavy: false,
                }),
                ..run.clone()
            },
            TextRun {
                len: run.len - marked.end,
                ..run
            },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect(),
        None => vec![run],
    };
    let line = window.text_system().shape_line(
        text,
        style.font_size.to_pixels(window.rem_size()),
        &runs,
        None,
    );
    let offset = (line.x_for_index(caret) - bounds.size.width + px(2.)).max(px(0.));
    SearchLineLayout {
        line,
        origin: point(bounds.left() - offset, bounds.top()),
    }
}
