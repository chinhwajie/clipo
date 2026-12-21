mod resize;

use gpui::{Decorations, Div, IntoElement, MouseButton, Window, div, prelude::*, px};

use crate::ui::{components::button, theme::Palette};

pub(in crate::ui) use resize::render as resize_edges;

pub(in crate::ui) fn frame(
    window: &Window,
    title: &'static str,
    resizable: bool,
    colors: Palette,
    content: impl IntoElement,
) -> Div {
    let frame = div().size_full();
    let Decorations::Client { tiling } = window.window_decorations() else {
        return frame.child(content);
    };
    if window.is_fullscreen() {
        return frame.child(content);
    }

    let controls = window.window_controls();
    let maximize = resizable && controls.maximize;
    let maximized = window.is_maximized();
    let titlebar = div()
        .h(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .pr_2()
        .bg(colors.canvas)
        .border_b_1()
        .border_color(colors.border)
        .text_color(colors.text)
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .pl_3()
                .text_size(px(13.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .on_mouse_down(MouseButton::Left, move |event, window, _| {
                    if maximize && event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .when(controls.window_menu, |title| {
                    title.on_mouse_down(MouseButton::Right, |event, window, _| {
                        window.show_window_menu(event.position);
                    })
                })
                .child(title),
        )
        .when(controls.minimize, |bar| {
            bar.child(
                control("Minimize", "−", colors).on_click(|_, window, _| window.minimize_window()),
            )
        })
        .when(maximize, |bar| {
            let (label, glyph) = if maximized {
                ("Restore", "❐")
            } else {
                ("Maximize", "□")
            };
            bar.child(control(label, glyph, colors).on_click(|_, window, _| window.zoom_window()))
        })
        .child(control("Close", "×", colors).on_click(|_, window, _| window.remove_window()));

    frame
        .relative()
        .flex()
        .flex_col()
        .when(!maximized && !tiling.is_tiled(), |frame| {
            frame.border_1().border_color(colors.border)
        })
        .child(titlebar)
        .child(div().flex_1().min_h_0().child(content))
        .when(resizable && !maximized, |frame| {
            frame.children(resize_edges())
        })
}

fn control(label: &'static str, glyph: &'static str, colors: Palette) -> gpui::Stateful<Div> {
    button(label, glyph, false, colors)
        .flex()
        .size(px(28.))
        .items_center()
        .justify_center()
        .p_0()
        .text_size(px(17.))
        .aria_label(label)
}
