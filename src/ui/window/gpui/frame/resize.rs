use gpui::{Div, div, prelude::*, px};

pub(in crate::ui) fn render() -> impl Iterator<Item = Div> {
    use gpui::{CursorStyle, MouseButton, ResizeEdge};

    use ResizeEdge::*;
    [
        Top,
        TopRight,
        Right,
        BottomRight,
        Bottom,
        BottomLeft,
        Left,
        TopLeft,
    ]
    .into_iter()
    .map(|edge| {
        let thickness = px(5.);
        let guide = div().absolute();
        let (guide, cursor) = match edge {
            Top => (
                guide.top_0().left(thickness).right(thickness).h(thickness),
                CursorStyle::ResizeUpDown,
            ),
            Bottom => (
                guide
                    .bottom_0()
                    .left(thickness)
                    .right(thickness)
                    .h(thickness),
                CursorStyle::ResizeUpDown,
            ),
            Left => (
                guide.left_0().top(thickness).bottom(thickness).w(thickness),
                CursorStyle::ResizeLeftRight,
            ),
            Right => (
                guide
                    .right_0()
                    .top(thickness)
                    .bottom(thickness)
                    .w(thickness),
                CursorStyle::ResizeLeftRight,
            ),
            TopLeft => (
                guide.top_0().left_0().size(thickness),
                CursorStyle::ResizeUpLeftDownRight,
            ),
            BottomRight => (
                guide.bottom_0().right_0().size(thickness),
                CursorStyle::ResizeUpLeftDownRight,
            ),
            TopRight => (
                guide.top_0().right_0().size(thickness),
                CursorStyle::ResizeUpRightDownLeft,
            ),
            BottomLeft => (
                guide.bottom_0().left_0().size(thickness),
                CursorStyle::ResizeUpRightDownLeft,
            ),
        };
        guide
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.start_window_resize(edge);
                cx.stop_propagation();
            })
    })
}
