use gpui::{Div, div, prelude::*};

use crate::ui::{components::button, theme::Palette};

use super::{UpdateStatus, check};

pub(in crate::ui) fn buttons(
    status: &UpdateStatus,
    colors: Palette,
    check_label: &'static str,
) -> Div {
    let can_check = status.can_check();
    div()
        .flex()
        .gap_2()
        .child(
            button("check-for-updates", check_label, false, colors)
                .when(!can_check, |button| button.text_color(colors.muted))
                .when(can_check, |button| button.on_click(|_, _, cx| check(cx))),
        )
        .when_some(status.action(), |row, (label, action)| {
            row.child(
                button("update-action", label, true, colors).on_click(move |_, _, cx| action(cx)),
            )
        })
}
