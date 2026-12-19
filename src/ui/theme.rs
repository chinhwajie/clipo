use gpui::{App, Context, Rgba, Window, WindowAppearance, rgb};

use crate::core::settings::{Settings, ThemeMode};

fn override_appearance(theme: ThemeMode) -> Option<WindowAppearance> {
    match theme {
        ThemeMode::FollowSystem => None,
        ThemeMode::Light => Some(WindowAppearance::Light),
        ThemeMode::Dark => Some(WindowAppearance::Dark),
    }
}

pub(super) fn appearance(window: &Window, cx: &App) -> WindowAppearance {
    override_appearance(cx.global::<Settings>().theme).unwrap_or_else(|| window.appearance())
}

pub(super) fn apply(theme: ThemeMode, cx: &mut App) {
    cx.set_window_appearance(override_appearance(theme));
    cx.refresh_windows();
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub canvas: Rgba,
    pub surface: Rgba,
    pub inset: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub selection: Rgba,
    pub hover: Rgba,
}

impl Palette {
    pub fn resolve(appearance: WindowAppearance) -> Self {
        let dark = matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        let mut palette = if dark {
            Self {
                canvas: rgb(0x1c1d1f),
                surface: rgb(0x202123),
                inset: rgb(0x27282a),
                border: rgb(0x343638),
                text: rgb(0xf0f1f2),
                muted: rgb(0xb1b4b8),
                selection: rgb(0x393d42),
                hover: rgb(0x292b2e),
            }
        } else {
            Self {
                canvas: rgb(0xf8f8f9),
                surface: rgb(0xfdfdfd),
                inset: rgb(0xffffff),
                border: rgb(0xdfdfe1),
                text: rgb(0x222326),
                muted: rgb(0x63666a),
                selection: rgb(0xe4e7eb),
                hover: rgb(0xeeeff1),
            }
        };
        if let Some(mut accent) = crate::platform::appearance::system_accent() {
            // Keep normal foreground text legible for light and dark accent colors.
            accent.a = if dark { 0.28 } else { 0.17 };
            palette.selection = palette.canvas.blend(accent);
        }
        palette
    }
}

pub(super) fn observe_system_appearance<T: 'static>(window: &mut Window, cx: &Context<T>) {
    cx.observe_window_appearance(window, |_, _, cx| cx.notify())
        .detach();
    cx.observe_window_activation(window, |_, _, cx| cx.notify())
        .detach();
}
