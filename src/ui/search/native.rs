#[cfg(target_os = "macos")]
use gpui::Focusable;
#[cfg(target_os = "windows")]
use gpui::{Bounds, Pixels, WindowAppearance, canvas};
use gpui::{Context, EventEmitter, FocusHandle, IntoElement, Render, Window, div, prelude::*, px};

use crate::ui::theme;

use super::{SearchCommand, SearchEvent};

#[cfg(target_os = "macos")]
use super::macos::Control;
#[cfg(target_os = "windows")]
use super::windows::Control;

/// Native adapters send committed text and commands over the same queue.
/// This preserves ordering and keeps platform callbacks out of GPUI updates.
pub(super) enum ControlEvent {
    Commit(String),
    Command(SearchCommand),
    #[cfg(target_os = "windows")]
    Action(Box<dyn gpui::Action>),
}

pub(in crate::ui) struct SearchField {
    focus: FocusHandle,
    control: Option<Control>,
    #[cfg(target_os = "windows")]
    placement: Option<(Bounds<Pixels>, f32, WindowAppearance)>,
    query: String,
}

impl EventEmitter<SearchEvent> for SearchField {}

impl SearchField {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (events, receiver) = async_channel::unbounded();
        cx.spawn_in(window, async move |field, cx| {
            while let Ok(event) = receiver.recv().await {
                let result = match event {
                    ControlEvent::Commit(query) => {
                        field.update(cx, |field, cx| field.set_query(query, cx))
                    }
                    ControlEvent::Command(command) => {
                        field.update(cx, |_, cx| cx.emit(SearchEvent::Command(command)))
                    }
                    #[cfg(target_os = "windows")]
                    ControlEvent::Action(action) => {
                        cx.update(|window, cx| window.dispatch_action(action, cx))
                    }
                };
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();
        #[cfg(target_os = "macos")]
        let control = Control::attach(window, cx, events);
        #[cfg(target_os = "macos")]
        let focus = control.as_ref().map_or_else(
            || cx.focus_handle(),
            |control| control.view.focus_handle(cx),
        );
        #[cfg(target_os = "windows")]
        let control = Control::attach(window, events);
        #[cfg(target_os = "windows")]
        let focus = cx.focus_handle();

        #[cfg(target_os = "windows")]
        cx.observe_window_activation(window, |field, window, cx| {
            if window.is_window_active() && field.focus.is_focused(window) {
                field.focus(window, cx);
            }
        })
        .detach();

        Self {
            focus,
            control,
            #[cfg(target_os = "windows")]
            placement: None,
            query: String::new(),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut gpui::App) {
        self.focus.focus(window, cx);
        #[cfg(target_os = "windows")]
        if let Some(control) = &self.control {
            control.focus();
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn composing(&self) -> bool {
        self.control.as_ref().is_some_and(Control::composing)
    }

    pub fn clear(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(control) = &self.control {
            control.clear();
        }
        self.set_query(String::new(), cx);
    }

    fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        if self.query != query {
            self.query = query;
            cx.emit(SearchEvent::QueryChanged);
        }
    }
}

#[cfg(target_os = "macos")]
impl Render for SearchField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::theme::Palette;

        let control = self.control.as_ref();
        if let Some(control) = control {
            control
                .view
                .set_background(Palette::resolve(theme::appearance(window, cx)).canvas, cx);
        }
        let row = div().w_full().h(px(26.));
        match control {
            Some(control) => row.child(control.view.clone()),
            None => row.track_focus(&self.focus).child("Search unavailable"),
        }
    }
}

#[cfg(target_os = "windows")]
impl Render for SearchField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().track_focus(&self.focus).flex_1().min_w_0().h(px(14.));
        if self.control.is_none() {
            return row.child("Search unavailable");
        }
        let field = cx.entity();
        row.child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, cx| {
                    if bounds.size.width <= px(0.) {
                        return;
                    }
                    let appearance = theme::appearance(window, cx);
                    let dirty = field.update(cx, |field, _| {
                        let placement = (bounds, window.scale_factor(), appearance);
                        field.placement.replace(placement) != Some(placement)
                    });
                    if dirty {
                        window.defer(cx, move |window, cx| {
                            if let Some(control) = field.read(cx).control.as_ref() {
                                control.place(bounds, window, appearance);
                            }
                        });
                    }
                },
            )
            .size_full(),
        )
    }
}
