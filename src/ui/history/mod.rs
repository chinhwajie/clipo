mod layout;
#[cfg(target_os = "linux")]
mod linux_resize;
mod selection;

use std::{sync::Arc, time::Duration};

use gpui::{
    Context, Entity, FocusHandle, IntoElement, KeyDownEvent, Render, ScrollStrategy,
    UniformListScrollHandle, Window, div, prelude::*, px,
};

use crate::{
    core::{
        history::{EntryId, EntryKind, EntrySummary, HistoryService, Page},
        settings::{SearchMode, Settings},
    },
    platform::{focus::ExternalApplication, window_placement::HistoryPlacement},
};

use selection::HistorySelection;

use super::{
    search::{SearchCommand, SearchEvent, SearchField},
    shortcuts::{CloseWindow, FocusSearch, HISTORY_KEY_CONTEXT},
    theme::{self, Palette, observe_system_appearance},
    window_manager::HistoryLayout,
};

pub(super) struct HistoryPanel {
    previous_app: Option<ExternalApplication>,
    focus: FocusHandle,
    search: Entity<SearchField>,
    results: HistorySelection,
    rows: Vec<EntrySummary>,
    anchors: Vec<u64>,
    more: bool,
    checking: bool,
    pending: usize,
    warning: Option<&'static str>,
    message: Option<&'static str>,
    copying: bool,
    searching: bool,
    page_job: Option<gpui::Task<()>>,
    preview_job: Option<gpui::Task<()>>,
    image_id: Option<EntryId>,
    image: Option<Arc<gpui::RenderImage>>,
    search_mode: SearchMode,
    scroll: UniformListScrollHandle,
}

impl HistoryPanel {
    pub(super) fn new(
        previous_app: Option<ExternalApplication>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_system_appearance(window, cx);
        cx.on_release(|view, cx| view.release_preview(cx)).detach();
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
        let search = cx.new(|cx| SearchField::new(window, cx));
        search.update(cx, |field, cx| field.focus(window, cx));
        cx.subscribe_in(
            &search,
            window,
            |view, input, event, window, cx| match event {
                SearchEvent::QueryChanged => {
                    let query = input.read(cx).query().to_owned();
                    if query != view.results.query() {
                        view.update_search(query, cx);
                    }
                }
                SearchEvent::Command(command) => view.handle_search_command(*command, window, cx),
            },
        )
        .detach();
        cx.observe_global::<Settings>(|view, cx| {
            let mode = cx.global::<Settings>().search_mode;
            if view.search_mode != mode {
                view.search_mode = mode;
                view.update_search(view.results.query().to_owned(), cx);
            }
        })
        .detach();
        cx.observe_global::<HistoryService>(|view, cx| view.refresh(cx))
            .detach();
        let mut view = Self {
            previous_app,
            focus: cx.focus_handle(),
            search,
            results: HistorySelection::new(Vec::new()),
            rows: Vec::new(),
            anchors: Vec::new(),
            more: false,
            checking: false,
            pending: 0,
            warning: None,
            message: None,
            copying: false,
            searching: false,
            page_job: None,
            preview_job: None,
            image_id: None,
            image: None,
            search_mode,
            scroll: UniformListScrollHandle::default(),
        };
        view.refresh(cx);
        view
    }

    fn update_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.anchors.clear();
        self.results.replace(query, Vec::new());
        self.rows.clear();
        self.update_preview(cx);
        self.more = false;
        self.message = None;
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.page_job = None;
        let history = cx.global::<HistoryService>().clone();
        let snapshot = history.snapshot();
        self.checking = snapshot.checking;
        self.pending = snapshot.pending;
        self.warning = snapshot.warning;
        let query = self.results.query().to_owned();
        if self.anchors.is_empty() && query.is_empty() {
            self.apply_page(snapshot.page, cx);
            return;
        }
        self.searching = true;
        let before = self.anchors.last().copied().unwrap_or(i64::MAX as u64);
        let mode = self.search_mode;
        self.page_job = Some(cx.spawn(async move |view, cx| {
            if !query.is_empty() {
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
            }
            let page = history.page(before, query, mode).recv().await;
            let _ = view.update(cx, |view, cx| {
                view.searching = false;
                if let Ok(Ok(page)) = page {
                    view.apply_page(page, cx);
                } else {
                    view.message = Some("History read failed");
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn apply_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.searching = false;
        let prior = self
            .results
            .selected_index()
            .filter(|&index| index > 0)
            .and_then(|_| self.results.selected_id());
        let old_first = self.results.entry_at(0);
        self.rows = page.rows;
        self.more = page.more;
        self.results.replace(
            self.results.query().to_owned(),
            self.rows.iter().map(|row| row.id).collect(),
        );
        if let Some(id) = prior
            && let Some(index) = self.rows.iter().position(|row| row.id == id)
        {
            self.results.select_entry(index, id);
        } else if !self.rows.is_empty() && old_first != self.results.entry_at(0) {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.update_preview(cx);
        cx.notify();
    }

    fn change_page(&mut self, older: bool, cx: &mut Context<Self>) {
        if self.searching {
            return;
        }
        if older
            && self.more
            && let Some(last) = self.rows.last()
        {
            self.anchors.push(last.copy_order);
        } else if older || self.anchors.pop().is_none() {
            return;
        }
        self.rows.clear();
        self.results
            .replace(self.results.query().to_owned(), Vec::new());
        self.message = None;
        self.refresh(cx);
    }

    fn selected(&self) -> Option<&EntrySummary> {
        self.results
            .selected_index()
            .and_then(|index| self.rows.get(index))
    }

    fn release_preview(&mut self, cx: &mut gpui::App) {
        if let Some(previous) = self.image.take() {
            cx.drop_image(previous, None);
        }
    }

    fn update_preview(&mut self, cx: &mut Context<Self>) {
        let selected = self
            .selected()
            .filter(|entry| entry.kind == EntryKind::Image)
            .map(|entry| entry.id);
        if self.image_id == selected {
            return;
        }
        self.image_id = selected;
        self.release_preview(cx);
        self.preview_job = None;
        if let Some(id) = selected {
            let receiver = cx.global::<HistoryService>().thumbnail(id);
            self.preview_job = Some(cx.spawn(async move |view, cx| {
                if let Ok(Ok(pixels)) = receiver.recv().await {
                    let _ = view.update(cx, |view, cx| {
                        if view.image_id == Some(id) {
                            view.image =
                                Some(Arc::new(gpui::RenderImage::new([image::Frame::new(
                                    pixels,
                                )])));
                            cx.notify();
                        }
                    });
                }
            }));
        }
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

    fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.copying || self.searching || self.checking {
            return;
        }
        let Some(id) = self.results.selected_id() else {
            return;
        };
        let history = cx.global::<HistoryService>();
        let latest = history.snapshot();
        if latest.checking
            || (self.anchors.is_empty()
                && self.results.query().is_empty()
                && self.results.entry_at(0) != latest.page.rows.first().map(|e| e.id))
        {
            self.refresh(cx);
            return;
        }
        self.copying = true;
        self.message = None;
        let receiver = history.copy(id);
        cx.spawn_in(window, async move |view, cx| {
            let result = receiver
                .recv()
                .await
                .unwrap_or(Err("Clipboard unavailable"));
            let _ = view.update_in(cx, |view, window, cx| {
                view.copying = false;
                match result {
                    Ok(()) => view.dismiss(window, cx),
                    Err(error) => {
                        view.message = Some(error);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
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
        let Some(command) = SearchCommand::from_key(&event.keystroke.key) else {
            return;
        };
        self.handle_search_command(command, window, cx);
        window.prevent_default();
        cx.stop_propagation();
    }

    fn handle_search_command(
        &mut self,
        command: SearchCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            SearchCommand::Previous | SearchCommand::Next => {
                self.message = None;
                let down = matches!(command, SearchCommand::Next);
                if down
                    && self.more
                    && self.results.selected_index() == self.results.len().checked_sub(1)
                {
                    self.change_page(true, cx);
                } else if !down
                    && !self.anchors.is_empty()
                    && self.results.selected_index() == Some(0)
                {
                    self.change_page(false, cx);
                } else {
                    self.results.move_selection(if down { 1 } else { -1 });
                    if let Some(index) = self.results.selected_index() {
                        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                    }
                    self.update_preview(cx);
                }
            }
            SearchCommand::Copy => self.copy_selected(window, cx),
            SearchCommand::Cancel if self.search.read(cx).query().is_empty() => {
                self.dismiss(window, cx);
            }
            SearchCommand::Cancel => self.search.update(cx, |field, cx| field.clear(window, cx)),
        }
        cx.notify();
    }
}

impl Render for HistoryPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Palette::resolve(theme::appearance(window, cx));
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
        let history = history.children(linux_resize::render());
        history
    }
}
