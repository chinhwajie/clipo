mod layout;
#[cfg(target_os = "linux")]
mod resize_edges;

use std::rc::Rc;

use gpui::{
    Context, Entity, FocusHandle, IntoElement, KeyDownEvent, Render, ScrollStrategy,
    UniformListScrollHandle, Window, div, prelude::*, px,
};

use crate::{
    application::{
        history::{HistoryResults, HistorySource},
        settings::{SearchMode, Settings},
    },
    platform::{self, focus::ExternalApplication, placement::HistoryPlacement},
};

use super::{
    key_bindings::{CloseWindow, FocusSearch, HISTORY_KEY_CONTEXT},
    search_field::{QueryChanged, SearchField},
    theme::{Palette, observe_system_appearance},
    windows::HistoryLayout,
};

pub(super) struct HistoryPanel {
    previous_app: Option<ExternalApplication>,
    focus: FocusHandle,
    search: Entity<SearchField>,
    results: HistoryResults,
    source: Rc<dyn HistorySource>,
    search_mode: SearchMode,
    scroll: UniformListScrollHandle,
}

impl HistoryPanel {
    pub(super) fn new(
        source: Rc<dyn HistorySource>,
        previous_app: Option<ExternalApplication>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_system_appearance(window, cx);
        let mut was_key = window.is_window_active();
        cx.observe_window_activation(window, move |_, window, _| {
            if window.is_window_active() {
                was_key = true;
            } else if was_key {
                window.remove_window();
            }
        })
        .detach();
        cx.observe_window_bounds(window, |_, window, cx| {
            let size = window.viewport_size();
            if size.width > px(0.)
                && size.height > px(0.)
                && cx.global::<HistoryLayout>().window_size != size
            {
                cx.global_mut::<HistoryLayout>().window_size = size;
            }
        })
        .detach();
        let search_mode = cx.global::<Settings>().search_mode;
        let search = cx.new(SearchField::new);
        search.update(cx, |field, cx| field.focus(window, cx));
        cx.subscribe(&search, |view, input, _: &QueryChanged, cx| {
            let query = input.read(cx).query().to_owned();
            if query != view.results.query() {
                view.update_search(query, cx);
            }
        })
        .detach();
        cx.observe_global::<Settings>(|view, cx| {
            let mode = cx.global::<Settings>().search_mode;
            if view.search_mode != mode {
                view.search_mode = mode;
                view.update_search(view.results.query().to_owned(), cx);
            }
        })
        .detach();
        Self {
            previous_app,
            focus: cx.focus_handle(),
            search,
            results: HistoryResults::new(source.search("", search_mode)),
            source,
            search_mode,
            scroll: UniformListScrollHandle::default(),
        }
    }

    fn update_search(&mut self, query: String, cx: &mut Context<Self>) {
        let matches = self.source.search(&query, self.search_mode);
        self.results.replace(query, matches);
        if self.results.selected_id().is_some() {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(super) fn reopen(
        &mut self,
        position: &HistoryPlacement,
        previous_app: Option<ExternalApplication>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !window.is_window_active() {
            self.previous_app = previous_app;
            position.apply(window);
        }
        self.focus_search(window, cx);
        window.activate_window();
    }

    #[cfg(target_os = "macos")]
    pub(super) fn is_opened_from(&self, application: &ExternalApplication) -> bool {
        self.previous_app
            .as_ref()
            .is_some_and(|original| original.is_same_app(application))
    }

    fn copy_selected(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self
            .results
            .selected_id()
            .and_then(|id| self.source.text(id))
        {
            platform::copy_text(text, cx);
            self.dismiss(window, cx);
        }
    }

    fn dismiss(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.previous_app.clone() {
            cx.defer(move |_| previous.restore_focus());
        }
        window.remove_window();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.read(cx).composing() {
            return;
        }
        match event.keystroke.key.as_str() {
            "up" | "down" => {
                self.results
                    .move_selection(if event.keystroke.key == "up" { -1 } else { 1 });
                if let Some(index) = self.results.selected_index() {
                    self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                }
            }
            "enter" => self.copy_selected(window, cx),
            "escape" if self.results.query().is_empty() => self.dismiss(window, cx),
            "escape" => self.search.update(cx, |field, cx| field.clear(window, cx)),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for HistoryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::resolve(window.appearance());
        let history = div()
            .key_context(HISTORY_KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_action(cx.listener(|view, _: &FocusSearch, window, cx| {
                view.focus_search(window, cx);
            }))
            .on_action(cx.listener(|view, _: &CloseWindow, window, cx| view.dismiss(window, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.canvas)
            .text_color(colors.text)
            .text_sm()
            .child(
                div()
                    .h(px(46.))
                    .px_3()
                    .flex_none()
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(colors.border)
                    .child(self.search_bar(colors, cx)),
            )
            .child(self.render_history(window.viewport_size().width, colors, cx));

        #[cfg(target_os = "linux")]
        let history = history.children(resize_edges::render());
        history
    }
}
