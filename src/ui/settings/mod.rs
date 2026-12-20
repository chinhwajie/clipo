mod capture_page;
mod general_page;
mod icons;
mod storage_page;
mod updates_page;

use gpui::{
    Context, Div, FocusHandle, IntoElement, KeyDownEvent, Render, Window, div, prelude::*, px,
};

use crate::core::history::HistoryService;
use crate::{core::settings::Settings, platform};

use super::{
    shortcuts::{
        CloseWindow, RECORDING_KEY_CONTEXT, SETTINGS_KEY_CONTEXT, change_history_shortcut,
    },
    theme::{self, Palette, observe_system_appearance},
    updates::UpdateStatus,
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
    Updates,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Storage => "Storage",
            Self::Updates => "Updates",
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
        cx.observe_global::<platform::desktop::taskbar_icon::TaskbarIconState>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<UpdateStatus>(|_, cx| cx.notify())
            .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_global::<HistoryService>(|_, cx| cx.notify())
            .detach();
        Self {
            section: Section::General,
            #[cfg(target_os = "macos")]
            login: platform::launch_at_login::enabled(),
            error: None,
            icon: std::sync::Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/assets/clipo-icon.png"
                ))
                .to_vec(),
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
                let shortcut = platform::shortcut_labels::shortcut_binding(key);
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

fn accent(colors: Palette) -> gpui::Rgba {
    platform::appearance::system_accent().unwrap_or(colors.muted)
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
        let colors = Palette::resolve(theme::appearance(window, cx));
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
                    .child(gpui::img(self.icon.clone()).size(px(32.)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Clipo"),
                    ),
            );
        for page in [
            Section::General,
            Section::Capture,
            Section::Storage,
            Section::Updates,
        ] {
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
                self.general(&settings, colors, window, cx),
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
            Section::Updates => (self.updates(&settings, colors, cx), ""),
        };
        let warning = self
            .error
            .or_else(|| match self.section {
                Section::General => platform::desktop::taskbar_icon::error(cx),
                _ => None,
            })
            .or(cx.global::<HistoryService>().snapshot().warning);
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
            .when(!caption.is_empty(), |content| {
                content.child(note(caption, colors))
            })
            .when_some(warning, |body, message| {
                body.child(note(message, colors).text_color(gpui::rgb(0xd8743b)))
            });
        let settings = div()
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
            .child(content);
        #[cfg(target_os = "linux")]
        let settings = super::linux_window::frame(window, "Clipo Settings", true, colors, settings);
        settings
    }
}

fn section(
    title: &'static str,
    description: impl Into<gpui::SharedString>,
    colors: Palette,
) -> Div {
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
                        .child(description.into()),
                ),
        )
}
