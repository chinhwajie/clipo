use gpui::{
    Context, Div, FocusHandle, IntoElement, KeyDownEvent, Render, Window, div, prelude::*, px,
};

use crate::{
    application::settings::{SearchMode, Settings},
    platform,
};

use super::{
    components::button,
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

pub(super) struct SettingsView {
    focus: FocusHandle,
    recording: ShortcutRecording,
}

impl SettingsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_system_appearance(window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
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

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::resolve(window.appearance());
        let settings = cx.global::<Settings>().clone();
        let mut modes = div().flex().gap_1().p_1().bg(colors.inset);
        for (id, label, mode) in [
            ("search-contains", "Contains", SearchMode::Contains),
            ("search-prefix", "Starts with", SearchMode::StartsWith),
        ] {
            modes = modes.child(
                button(id, label, mode == settings.search_mode, colors).on_click(cx.listener(
                    move |_, _, _, cx| {
                        cx.global_mut::<Settings>().search_mode = mode;
                        cx.notify();
                    },
                )),
            );
        }

        let shortcut = if self.recording.is_active() {
            "Press shortcut…".to_owned()
        } else {
            settings
                .history_shortcut
                .as_deref()
                .map(platform::shortcut_label)
                .unwrap_or_else(|| "Record".to_owned())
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
            .gap_2()
            .child(
                button("record-shortcut", shortcut, true, colors)
                    .on_click(cx.listener(|view, _, window, cx| view.toggle_recording(window, cx))),
            )
            .when(
                settings.history_shortcut.is_some() && !self.recording.is_active(),
                |controls| {
                    controls.child(button("clear-shortcut", "Clear", false, colors).on_click(
                        cx.listener(|_, _, _, cx| {
                            if change_history_shortcut(None, cx).is_ok() {
                                cx.notify();
                            }
                        }),
                    ))
                },
            );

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
            .bg(colors.canvas)
            .text_color(colors.text)
            .text_sm()
            .overflow_y_scroll()
            .px_3()
            .py_2()
            .child(section("Open Clipo", shortcut_help, colors).child(shortcut_controls))
            .child(
                section("Search matching", "Applied to your history search.", colors).child(modes),
            )
            .child(
                div()
                    .mt_2()
                    .text_xs()
                    .text_color(colors.muted)
                    .child("Settings apply to this session."),
            )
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
                .flex()
                .flex_col()
                .gap_1()
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(title))
                .child(div().text_xs().text_color(colors.muted).child(description)),
        )
}
