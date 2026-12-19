use gpui::{Div, SharedString, Stateful, div, prelude::*, px};

use super::theme::Palette;

pub(super) fn button(
    id: &'static str,
    label: impl Into<SharedString>,
    selected: bool,
    colors: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .py_1()
        .flex_none()
        .rounded(px(2.))
        .cursor_pointer()
        .when(selected, |button| button.bg(colors.selection))
        .hover(move |button| {
            button.bg(if selected {
                colors.selection
            } else {
                colors.hover
            })
        })
        .child(label.into())
}
