mod icons;
mod storage;

use gpui::{
    Context, Div, FocusHandle, IntoElement, KeyDownEvent, Render, Window, div, prelude::*, px,
};

use crate::application::engine::History;
use crate::{
    application::settings::{SearchMode, Settings},
    platform,
};

use super::{
    key_bindings::{
        CloseWindow, RECORDING_KEY_CONTEXT, SETTINGS_KEY_CONTEXT, change_history_shortcut,
    },
    theme::{Palette, observe_system_appearance},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ShortcutRecording {
    #[default]
    Idle,
    Waiting,
    Rejected,
}

impl ShortcutRecording {
    fn is_active(self) -> bool {
        self != Self::Idle
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Section {
    #[default]
    General,
    Capture,
    Storage,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Storage => "Storage",
        }
    }
}

pub(super) struct SettingsView {
    section: Section,
    #[cfg(target_os = "macos")]
    login: bool,
    error: Option<&'static str>,
    icon: std::sync::Arc<gpui::Image>,
    focus: FocusHandle,
    recording: ShortcutRecording,
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_system_appearance(window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_global::<History>(|_, cx| cx.notify()).detach();
        Self {
            section: Section::General,
            #[cfg(target_os = "macos")]
            login: platform::login::enabled(),
            error: None,
            icon: std::sync::Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!("../../assets/clipo-icon.png").to_vec(),
            )),
            focus,
            recording: ShortcutRecording::Idle,
        }
    }

    fn toggle_recording(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = if self.recording.is_active() {
            ShortcutRecording::Idle
        } else {
            ShortcutRecording::Waiting
        };
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.recording.is_active() {
            let modifiers = key.modifiers;
            if key.key == "escape" {
                self.recording = ShortcutRecording::Idle;
            } else if !key.key.is_empty()
                && (modifiers.control || modifiers.alt || modifiers.platform)
            {
                let shortcut = platform::shortcut_binding(key);
                self.recording = if change_history_shortcut(Some(shortcut), cx).is_ok() {
                    ShortcutRecording::Idle
                } else {
                    ShortcutRecording::Rejected
                };
            }
        } else if key.key == "escape" {
            window.remove_window();
        } else {
            return;
        }

        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

impl SettingsView {
    fn general(&self, settings: &Settings, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut modes = div()
            .flex()
            .flex_none()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.canvas);
        for (id, label, mode) in [
            ("search-contains", "Contains", SearchMode::Contains),
            ("search-prefix", "Starts with", SearchMode::StartsWith),
        ] {
            let selected = mode == settings.search_mode;
            modes = modes.child(
                control(id, colors)
                    .when(selected, |segment| {
                        segment
                            .bg(colors.selection)
                            .font_weight(gpui::FontWeight::MEDIUM)
                    })
                    .when(!selected, |segment| {
                        segment
                            .text_color(colors.muted)
                            .hover(move |style| style.bg(colors.hover))
                    })
                    .child(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.global_mut::<Settings>().search_mode = mode;
                        cx.notify();
                    })),
            );
        }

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
                    platform::shortcut_keys(binding)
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

        let group = group(colors);
        #[cfg(target_os = "macos")]
        let group = group.child(
            section(
                "Launch at login",
                "Start in the menu bar when you sign in.",
                colors,
            )
            .child(toggle("launch", self.login, colors).on_click(cx.listener(
                |view, _, _, cx| {
                    if platform::login::set_enabled(!view.login).is_ok() {
                        view.login = !view.login;
                        view.error = None;
                    } else {
                        view.error = Some("Could not update the login item.");
                    }
                    cx.notify();
                },
            ))),
        );
        group
            .child(section("Open Clipo", shortcut_help, colors).child(shortcut_controls))
            .child(
                section(
                    "Search matching",
                    "Match anywhere or from the start.",
                    colors,
                )
                .child(modes),
            )
    }

    fn capture(&self, settings: &Settings, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut panel = group(colors);
        type Flag = fn(&mut Settings) -> &mut bool;
        let options: [(&str, &str, bool, Flag); 3] = [
            (
                "Text",
                "Plain text and links up to 1 MiB.",
                settings.save_text,
                |s| &mut s.save_text,
            ),
            (
                "Images",
                "Screenshots and copied images up to 64 MiB.",
                settings.save_images,
                |s| &mut s.save_images,
            ),
            (
                "Files",
                "Keep references to files and folders.",
                settings.save_files,
                |s| &mut s.save_files,
            ),
        ];
        for (label, help, value, flag) in options {
            panel = panel.child(section(label, help, colors).child(
                toggle(label, value, colors).on_click(cx.listener(move |_, _, _, cx| {
                    let option = flag(cx.global_mut::<Settings>());
                    *option = !*option;
                    cx.notify();
                })),
            ));
        }
        panel
    }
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

fn accent(colors: Palette) -> gpui::Rgba {
    platform::system_accent().unwrap_or(colors.muted)
}

fn toggle(id: &'static str, enabled: bool, colors: Palette) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .w(px(32.))
        .h(px(18.))
        .p(px(2.))
        .rounded_full()
        .cursor_pointer()
        .bg(if enabled {
            accent(colors)
        } else {
            colors.muted
        })
        .when(enabled, |switch| switch.justify_end())
        .child(div().size(px(14.)).rounded_full().bg(gpui::rgb(0xffffff)))
}

fn group(colors: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .bg(colors.inset)
        .rounded(px(8.))
        .border_1()
        .border_color(colors.border)
        .px_4()
}

fn note(text: impl Into<gpui::SharedString>, colors: Palette) -> Div {
    div()
        .mt_3()
        .text_size(px(12.))
        .line_height(px(17.))
        .text_color(colors.muted)
        .child(text.into())
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::resolve(window.appearance());
        let settings = cx.global::<Settings>().clone();
        let mut sidebar = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(152.))
            .h_full()
            .p_3()
            .gap_1()
            .bg(colors.canvas)
            .border_r_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py_2()
                    .mb_2()
                    .child(gpui::img(self.icon.clone()).size(px(20.)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Clipo"),
                    ),
            );
        for page in [Section::General, Section::Capture, Section::Storage] {
            let active = self.section == page;
            sidebar = sidebar.child(
                div()
                    .id(page.title())
                    .flex()
                    .items_center()
                    .h(px(32.))
                    .px_2()
                    .text_size(px(13.))
                    .gap_2()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .when(active, |row| {
                        row.bg(colors.selection)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                    })
                    .when(!active, |row| row.hover(move |s| s.bg(colors.hover)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.section = page;
                        view.error = None;
                        view.recording = ShortcutRecording::Idle;
                        cx.notify();
                    }))
                    .child(icons::icon(
                        page,
                        if active { colors.text } else { colors.muted },
                    ))
                    .child(page.title()),
            );
        }
        let (body, caption) = match self.section {
            Section::General => (
                self.general(&settings, colors, cx),
                "Changes are saved automatically on this device.",
            ),
            Section::Capture => (
                self.capture(&settings, colors, cx),
                "Changes affect future copies. Existing history is kept.",
            ),
            Section::Storage => (
                self.storage(&settings, colors, cx),
                "Lowering a saved limit removes the oldest items immediately.",
            ),
        };
        let warning = self.error.or(cx.global::<History>().snapshot().warning);
        let content = div()
            .id("settings-body")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .p_6()
            .child(
                div()
                    .text_size(px(23.))
                    .line_height(px(29.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .mb_4()
                    .child(self.section.title()),
            )
            .child(body)
            .child(note(caption, colors))
            .when_some(warning, |body, message| {
                body.child(note(message, colors).text_color(gpui::rgb(0xd8743b)))
            });
        div()
            .id("settings")
            .key_context(if self.recording.is_active() {
                RECORDING_KEY_CONTEXT
            } else {
                SETTINGS_KEY_CONTEXT
            })
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .size_full()
            .flex()
            .bg(colors.surface)
            .text_color(colors.text)
            .text_size(px(13.))
            .line_height(px(18.))
            .child(sidebar)
            .child(content)
    }
}

fn section(title: &'static str, description: &'static str, colors: Palette) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .min_h(px(58.))
        .py_2()
        .border_b_1()
        .border_color(colors.border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().font_weight(gpui::FontWeight::MEDIUM).child(title))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(colors.muted)
                        .child(description),
                ),
        )
}
