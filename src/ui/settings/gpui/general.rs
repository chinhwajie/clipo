use gpui::{App, Context, Div, div, prelude::*, px};

use crate::ui::{shortcuts::change_history_shortcut, theme};
use crate::{
    core::settings::{SearchMode, Settings, ThemeMode},
    platform,
};

use super::{Palette, SettingsView, ShortcutRecording, accent, group, section, toggle};

impl SettingsView {
    pub(super) fn general(
        &self,
        settings: &Settings,
        colors: Palette,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let search_modes = segmented_control(
            &[
                ("search-contains", "Contains", SearchMode::Contains),
                ("search-prefix", "Starts with", SearchMode::StartsWith),
            ],
            settings.search_mode,
            colors,
            cx,
            |mode, cx| cx.global_mut::<Settings>().search_mode = mode,
        );
        let themes = segmented_control(
            &[
                ("theme-system", "Follow System", ThemeMode::FollowSystem),
                ("theme-light", "Light", ThemeMode::Light),
                ("theme-dark", "Dark", ThemeMode::Dark),
            ],
            settings.theme,
            colors,
            cx,
            |mode, cx| {
                if cx.global::<Settings>().theme != mode {
                    cx.global_mut::<Settings>().theme = mode;
                    cx.defer(move |cx| theme::apply(mode, cx));
                }
            },
        );

        let shortcut = if self.recording.is_active() {
            control("record-shortcut", colors)
                .border_1()
                .border_color(accent(colors))
                .bg(colors.selection)
                .child("Press shortcut…")
        } else if let Some(binding) = settings.history_shortcut.as_deref() {
            control("record-shortcut", colors)
                .px(px(4.))
                .gap(px(6.))
                .hover(move |style| style.bg(colors.hover))
                .children(
                    platform::shortcut_labels::shortcut_keys(binding)
                        .into_iter()
                        .map(|key| keycap(key, colors)),
                )
        } else {
            control("record-shortcut", colors)
                .border_1()
                .border_color(colors.border)
                .bg(colors.surface)
                .hover(move |style| style.bg(colors.hover))
                .child("Record")
        };
        let shortcut_help = if self.recording == ShortcutRecording::Rejected {
            "Shortcut unavailable. Choose another or press Esc."
        } else if self.recording.is_active() {
            "Use Ctrl, Alt or the system modifier. Esc cancels."
        } else if platform::desktop::has_global_shortcut(cx) {
            "Opens clipboard history from other apps."
        } else if settings.history_shortcut.is_some() {
            "System shortcut unavailable. Works in Clipo only."
        } else {
            "Record a shortcut to open clipboard history."
        };

        let shortcut_controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(
                shortcut
                    .on_click(cx.listener(|view, _, window, cx| view.toggle_recording(window, cx))),
            )
            .when(
                settings.history_shortcut.is_some() && !self.recording.is_active(),
                |controls| {
                    controls.child(
                        control("clear-shortcut", colors)
                            .border_1()
                            .border_color(colors.border)
                            .text_color(colors.muted)
                            .hover(move |style| style.bg(colors.hover).text_color(colors.text))
                            .child("Clear")
                            .on_click(cx.listener(|_, _, _, cx| {
                                if change_history_shortcut(None, cx).is_ok() {
                                    cx.notify();
                                }
                            })),
                    )
                },
            );

        let group = group(colors)
            .child(section("Appearance", "Applies to history and settings.", colors).child(themes));
        #[cfg(target_os = "macos")]
        let group = group.child(
            section(
                "Launch at login",
                "Start in the menu bar when you sign in.",
                colors,
            )
            .child(toggle("launch", self.login, colors).on_click(cx.listener(
                |view, _, _, cx| {
                    if platform::launch_at_login::set_enabled(!view.login).is_ok() {
                        view.login = !view.login;
                        view.error = None;
                    } else {
                        view.error = Some("Could not update the login item.");
                    }
                    cx.notify();
                },
            ))),
        );
        #[cfg(target_os = "windows")]
        let group = group.child({
            let registered = platform::launch_at_login::registered();
            let (label, help) = match registered {
                Ok(true) => (
                    "Manage in Windows",
                    "Turn login startup on or off in Windows Settings.",
                ),
                Ok(false) => (
                    "Add to Startup apps",
                    "Start Clipo in the notification area when you sign in.",
                ),
                Err(_) => (
                    "Manage in Windows",
                    "Could not read Clipo’s startup registration.",
                ),
            };
            section("Launch at login", help, colors).child(
                control("launch", colors)
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.surface)
                    .hover(move |style| style.bg(colors.hover))
                    .child(label)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if matches!(registered, Ok(false)) {
                            view.error = match platform::launch_at_login::register() {
                                Ok(()) => None,
                                Err(error) => {
                                    eprintln!(
                                        "Could not register Clipo for login startup: {error:#}"
                                    );
                                    Some("Could not add Clipo to Windows Startup apps.")
                                }
                            };
                            cx.notify();
                        } else {
                            cx.open_url("ms-settings:startupapps");
                        }
                    })),
            )
        });
        let group = group.children(platform::desktop::taskbar_icon::control(window).map(
            |control| {
                section(control.label, control.help, colors).child(
                    toggle("hide-dock", settings.hide_taskbar_icon, colors).on_click(cx.listener(
                        |_, _, window, cx| platform::desktop::taskbar_icon::toggle(window, cx),
                    )),
                )
            },
        ));
        #[cfg(target_os = "macos")]
        let group = group.child(
            section(
                "Hold ⌘Q to quit",
                "Prevent accidental quits from the history window.",
                colors,
            )
            .child(
                toggle("hold-to-quit", settings.hold_to_quit, colors).on_click(cx.listener(
                    |_, _, _, cx| {
                        let settings = cx.global_mut::<Settings>();
                        settings.hold_to_quit = !settings.hold_to_quit;
                        cx.notify();
                    },
                )),
            ),
        );
        let group = group.child(
            section(
                "Show history preview",
                "Show the preview pane beside the history list.",
                colors,
            )
            .child(
                toggle(
                    "show-history-preview",
                    settings.show_history_preview,
                    colors,
                )
                .on_click(cx.listener(|_, _, _, cx| {
                    let settings = cx.global_mut::<Settings>();
                    settings.show_history_preview = !settings.show_history_preview;
                    cx.notify();
                })),
            ),
        );
        group
            .child(section("Open Clipo", shortcut_help, colors).child(shortcut_controls))
            .child(
                section(
                    "Search matching",
                    "Match anywhere or from the start.",
                    colors,
                )
                .child(search_modes),
            )
    }
}

fn segmented_control<T: Copy + Eq + 'static>(
    options: &[(&'static str, &'static str, T)],
    selected: T,
    colors: Palette,
    cx: &mut Context<SettingsView>,
    select: fn(T, &mut App),
) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.canvas)
        .children(options.iter().map(|&(id, label, value)| {
            let active = value == selected;
            control(id, colors)
                .when(active, |segment| {
                    segment
                        .bg(colors.selection)
                        .font_weight(gpui::FontWeight::MEDIUM)
                })
                .when(!active, |segment| {
                    segment
                        .text_color(colors.muted)
                        .hover(move |style| style.bg(colors.hover))
                })
                .child(label)
                .on_click(cx.listener(move |_, _, _, cx| {
                    select(value, cx);
                    cx.notify();
                }))
        }))
}

fn control(id: &'static str, colors: Palette) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px(px(9.))
        .rounded(px(5.))
        .text_size(px(12.))
        .text_color(colors.text)
        .cursor_pointer()
}

fn keycap(key: String, colors: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(26.))
        .h(px(26.))
        .px(px(6.))
        .rounded(px(5.))
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface)
        .text_size(px(14.))
        .line_height(px(18.))
        .child(key)
}
