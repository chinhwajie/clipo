mod layout;
#[cfg(target_os = "macos")]
mod quit_confirmation;

use std::{sync::Arc, time::Duration};

use gpui::{
    Context, Entity, FocusHandle, IntoElement, KeyDownEvent, Pixels, Render, ScrollStrategy,
    UniformListScrollHandle, Window, div, prelude::*, px,
};

use crate::{
    core::{
        history::{EntryId, HistoryService, Page},
        settings::{SearchMode, Settings},
    },
    platform::{
        focus::ExternalApplication,
        window_placement::{HistoryPlacement, resize_history},
    },
};

use super::{
    geometry,
    results::{HistoryResults, PageArrival, preview_image},
};

use crate::ui::{
    search::{SearchCommand, SearchEvent, SearchField},
    shortcuts::{CloseWindow, FocusSearch, HISTORY_KEY_CONTEXT},
    theme::{self, Palette, observe_system_appearance},
    window::HISTORY_WINDOW_MOVABLE,
};

struct PreviewResize {
    target_width: Pixels,
    list_width: Pixels,
    _timeout: gpui::Task<()>,
}

const HISTORY_READ_FAILED: &str = "History read failed";

pub(in crate::ui) struct HistoryPanel {
    previous_app: Option<ExternalApplication>,
    focus: FocusHandle,
    search: Entity<SearchField>,
    results: HistoryResults,
    page_arrival: Option<PageArrival>,
    checking: bool,
    pending: usize,
    warning: Option<&'static str>,
    message: Option<&'static str>,
    copying: bool,
    page_job: Option<gpui::Task<()>>,
    preview_job: Option<gpui::Task<()>>,
    image_id: Option<EntryId>,
    image: Option<Arc<gpui::RenderImage>>,
    search_mode: SearchMode,
    show_preview: bool,
    preview_resize_pending: Option<PreviewResize>,
    #[cfg(target_os = "macos")]
    quit_confirmation: Option<gpui::Task<()>>,
    #[cfg(target_os = "macos")]
    quit_key: Option<crate::platform::desktop::QuitKeyMonitor>,
    scroll: UniformListScrollHandle,
}

impl HistoryPanel {
    pub(in crate::ui) fn new(
        previous_app: Option<ExternalApplication>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        observe_system_appearance(window, cx);
        cx.on_release(|view, cx| {
            view.release_preview(cx);
            geometry::save(cx);
        })
        .detach();
        let mut was_key = window.is_window_active();
        cx.observe_window_activation(window, move |_view, window, _cx| {
            if window.is_window_active() {
                was_key = true;
            } else {
                #[cfg(target_os = "macos")]
                _view.cancel_quit_hold(_cx);
                if was_key {
                    window.remove_window();
                }
            }
        })
        .detach();
        let mut viewport = window.viewport_size();
        cx.observe_window_bounds(window, move |view, window, cx| {
            let size = window.viewport_size();
            if size == viewport {
                return;
            }
            let width_changed = viewport.width != size.width;
            viewport = size;
            if !window.is_window_active() || size.width <= px(0.) || size.height <= px(0.) {
                return;
            }
            let mut geometry = geometry::current(cx);
            if width_changed {
                if let Some(resize) = &view.preview_resize_pending {
                    if (size.width - resize.target_width).as_f32().abs() <= 1. {
                        view.preview_resize_pending = None;
                    }
                } else {
                    geometry::remember_resize(&mut geometry, size.width, view.show_preview);
                }
            }
            geometry.height = size.height.as_f32().round() as u32;
            geometry::update(cx, geometry);
        })
        .detach();
        let settings = cx.global::<Settings>();
        let search_mode = settings.search_mode;
        let show_preview = settings.show_history_preview;
        #[cfg(target_os = "macos")]
        let quit_key = Self::observe_quit_key(window, settings.hold_to_quit, cx);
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
        let mut preview_setting = show_preview;
        cx.observe_global_in::<Settings>(window, move |view, window, cx| {
            let settings = cx.global::<Settings>();
            let mode = settings.search_mode;
            #[cfg(target_os = "macos")]
            view.set_quit_guard(settings.hold_to_quit);
            if preview_setting != settings.show_history_preview {
                preview_setting = settings.show_history_preview;
                view.set_preview(preview_setting, window, cx);
            }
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
            results: HistoryResults::default(),
            page_arrival: None,
            checking: false,
            pending: 0,
            warning: None,
            message: None,
            copying: false,
            page_job: None,
            preview_job: None,
            image_id: None,
            image: None,
            search_mode,
            show_preview,
            preview_resize_pending: None,
            #[cfg(target_os = "macos")]
            quit_confirmation: None,
            #[cfg(target_os = "macos")]
            quit_key,
            scroll: UniformListScrollHandle::default(),
        };
        view.refresh(cx);
        view
    }

    fn update_search(&mut self, query: String, cx: &mut Context<Self>) {
        self.results.clear();
        self.update_preview(cx);
        self.message = None;
        self.load_results(query, cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load_results(self.results.query().to_owned(), cx);
    }

    fn load_results(&mut self, query: String, cx: &mut Context<Self>) {
        let history = cx.global::<HistoryService>().clone();
        let snapshot = history.snapshot();
        self.checking = snapshot.checking;
        self.pending = snapshot.pending;
        self.warning = snapshot.warning;
        if query.is_empty() && self.results.matches_first_page(&snapshot.page) {
            cx.notify();
            return;
        }
        self.page_job = None;
        self.page_arrival = None;
        let request = self.results.request(query.clone());
        if query.is_empty() {
            self.apply_page(snapshot.page, cx);
            return;
        }
        let mode = self.search_mode;
        self.page_job = Some(cx.spawn(async move |view, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let page = history.page(i64::MAX as u64, query, mode).recv().await;
            let _ = view.update(cx, |view, cx| {
                if !view.results.complete(request) {
                    return;
                }
                if let Ok(Ok(page)) = page {
                    view.apply_page(page, cx);
                } else {
                    view.message = Some(HISTORY_READ_FAILED);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn apply_page(&mut self, page: Page, cx: &mut Context<Self>) {
        let prior = self
            .results
            .selected_index()
            .filter(|&index| index > 0)
            .and_then(|_| self.results.selected().map(|entry| entry.id));
        let first = self.results.rows().first().map(|entry| entry.id);
        self.results.replace(page, prior);
        let first_now = self.results.rows().first().map(|entry| entry.id);
        if let Some(first_now) = first_now
            && first != Some(first_now)
            && prior != Some(first_now)
            && self.results.selected_index() == Some(0)
        {
            self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        }
        self.update_preview(cx);
        cx.notify();
    }

    fn load_next_page(&mut self, arrival: Option<PageArrival>, cx: &mut Context<Self>) {
        let Some(before) = self.results.rows().last().map(|entry| entry.copy_order) else {
            return;
        };
        let query = self.search.read(cx).query().to_owned();
        if self.results.is_current(&query) && self.results.more() && arrival.is_some() {
            self.page_arrival = arrival;
        }
        let Some(request) = self.results.request_more(&query) else {
            return;
        };
        self.message = None;
        let response = cx
            .global::<HistoryService>()
            .page(before, query, self.search_mode);
        self.page_job = Some(cx.spawn(async move |view, cx| {
            let page = response.recv().await;
            let _ = view.update(cx, |view, cx| {
                if !view.results.complete(request) {
                    return;
                }
                let arrival = view.page_arrival.take();
                match page {
                    Ok(Ok(page)) => view.append_page(page, arrival, cx),
                    _ => view.message = Some(HISTORY_READ_FAILED),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn append_page(&mut self, page: Page, arrival: Option<PageArrival>, cx: &mut Context<Self>) {
        let start = self.results.append(page);
        match arrival {
            Some(PageArrival::LastPage) if self.results.more() => self.load_next_page(arrival, cx),
            Some(PageArrival::LastPage) => {
                if let Some(index) = self.results.page_starts().last().copied() {
                    self.select_and_scroll(index, ScrollStrategy::Top, cx);
                }
            }
            Some(PageArrival::NextRow | PageArrival::NextPage) => {
                if let Some(index) = start {
                    let strategy = if arrival == Some(PageArrival::NextRow) {
                        ScrollStrategy::Nearest
                    } else {
                        ScrollStrategy::Top
                    };
                    self.select_and_scroll(index, strategy, cx);
                }
            }
            None => {}
        }
    }

    fn select_and_scroll(
        &mut self,
        index: usize,
        strategy: ScrollStrategy,
        cx: &mut Context<Self>,
    ) {
        if let Some(entry) = self.results.rows().get(index)
            && self.results.select(index, entry.id)
        {
            let page = self.results.page_index(index);
            if strategy == ScrollStrategy::Top {
                self.scroll.scroll_to_item_strict(index + page, strategy);
            } else {
                self.scroll.scroll_to_item(index + page + 1, strategy);
            }
            self.update_preview(cx);
        }
    }

    fn current_page(&self) -> usize {
        let scroll = self.scroll.0.borrow();
        let top = -scroll.base_handle.offset().y;
        let height = scroll.base_handle.bounds().size.height;
        let row_height = px(layout::HISTORY_ROW_HEIGHT);
        if let Some(index) = self.results.selected_index() {
            let page = self.results.page_index(index);
            let row_top = row_height * (index + page + 1);
            if scroll.deferred_scroll_to_item.is_some()
                || (row_top < top + height && row_top + row_height > top)
            {
                return page;
            }
        }
        self.results
            .page_starts()
            .iter()
            .enumerate()
            .take_while(|&(page, &start)| row_height * (start + page) <= top)
            .count()
            .saturating_sub(1)
    }

    fn release_preview(&mut self, cx: &mut gpui::App) {
        if let Some(previous) = self.image.take() {
            cx.drop_image(previous, None);
        }
    }

    fn set_preview_preference(
        &mut self,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cx.global::<Settings>().show_history_preview != visible {
            cx.global_mut::<Settings>().show_history_preview = visible;
        }
        self.set_preview(visible, window, cx);
    }

    fn set_preview(&mut self, visible: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.show_preview != visible {
            let geometry = geometry::current(cx);
            let viewport_width = window.viewport_size().width;
            let list_width = if let Some(pending) = &self.preview_resize_pending {
                pending.list_width
            } else if self.show_preview {
                geometry::panes(viewport_width, geometry.split_permille).0
            } else {
                viewport_width
            };
            self.show_preview = visible;
            let width = geometry::preview_target_width(geometry, visible, list_width);
            if self.preview_resize_pending.is_some() || width != viewport_width {
                let target_width = resize_history(window, width, cx);
                self.preview_resize_pending = Some(PreviewResize {
                    target_width,
                    list_width,
                    // Some window managers can override or ignore a requested size.
                    _timeout: cx.spawn_in(window, async move |view, cx| {
                        cx.background_executor()
                            .timer(geometry::PREVIEW_RESIZE_TIMEOUT)
                            .await;
                        let _ = view.update(cx, |view, cx| {
                            view.preview_resize_pending = None;
                            cx.notify();
                        });
                    }),
                });
            }
        }
        self.update_preview(cx);
        cx.notify();
    }

    fn update_preview(&mut self, cx: &mut Context<Self>) {
        let selected = preview_image(self.results.selected(), self.show_preview);
        if self.image_id == selected {
            return;
        }
        self.image_id = selected;
        self.release_preview(cx);
        self.preview_job = None;
        if let Some(id) = selected {
            let receiver = cx.global::<HistoryService>().thumbnail(id);
            self.preview_job = Some(cx.spawn(async move |view, cx| {
                let image = receiver.recv().await;
                let _ = view.update(cx, |view, cx| {
                    if view.image_id == Some(id) {
                        if let Ok(Ok(pixels)) = image {
                            view.image =
                                Some(Arc::new(gpui::RenderImage::new([image::Frame::new(
                                    pixels,
                                )])));
                        }
                        view.preview_job = None;
                        cx.notify();
                    }
                });
            }));
        }
    }

    pub(in crate::ui) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(in crate::ui) fn reopen(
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
        crate::platform::desktop::activate_history_window(window, cx);
    }

    #[cfg(target_os = "macos")]
    pub(in crate::ui) fn is_opened_from(&self, application: &ExternalApplication) -> bool {
        self.previous_app
            .as_ref()
            .is_some_and(|original| original.is_same_app(application))
    }

    fn copy_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .results
            .copy_allowed(self.search.read(cx).query(), self.checking, self.copying)
        {
            return;
        }
        let Some(id) = self.results.selected().map(|entry| entry.id) else {
            return;
        };
        let history = cx.global::<HistoryService>();
        let latest = history.snapshot();
        if latest.checking
            || (self.results.query().is_empty()
                && self.results.rows().first().map(|entry| entry.id)
                    != latest.page.rows.first().map(|e| e.id))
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
        let command = SearchCommand::from_keystroke(
            &event.keystroke,
            !self.search.read(cx).query().is_empty(),
        );
        let Some(command) = command else {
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
            SearchCommand::ShowPreview => self.set_preview_preference(true, window, cx),
            SearchCommand::HidePreview => self.set_preview_preference(false, window, cx),
            SearchCommand::Previous | SearchCommand::Next => {
                self.message = None;
                self.page_arrival = None;
                let down = matches!(command, SearchCommand::Next);
                if down && self.results.more() && self.results.at_end() {
                    self.load_next_page(Some(PageArrival::NextRow), cx);
                } else {
                    self.results.move_selection(if down { 1 } else { -1 });
                    if let Some(index) = self.results.selected_index() {
                        self.select_and_scroll(index, ScrollStrategy::Nearest, cx);
                    }
                }
            }
            SearchCommand::PreviousPage | SearchCommand::NextPage => {
                self.message = None;
                self.page_arrival = None;
                let down = command == SearchCommand::NextPage;
                if let Some(index) = self.results.page_target(self.current_page(), down) {
                    self.select_and_scroll(index, ScrollStrategy::Top, cx);
                } else if down {
                    self.load_next_page(Some(PageArrival::NextPage), cx);
                }
            }
            SearchCommand::FirstPage | SearchCommand::LastPage => {
                self.message = None;
                self.page_arrival = None;
                if command == SearchCommand::FirstPage {
                    self.select_and_scroll(0, ScrollStrategy::Top, cx);
                } else if self.results.more() {
                    self.load_next_page(Some(PageArrival::LastPage), cx);
                } else if let Some(index) = self.results.page_starts().last().copied() {
                    self.select_and_scroll(index, ScrollStrategy::Top, cx);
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
            .text_size(px(13.))
            .line_height(px(17.))
            .child(
                div()
                    .h(px(40.))
                    .px_3()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(colors.border)
                    .when(HISTORY_WINDOW_MOVABLE, |header| {
                        header.child(layout::window_drag_handle(colors))
                    })
                    .child(self.search_bar(colors, cx))
                    .child(self.preview_toggle(colors, cx)),
            )
            .child(self.render_history(window.viewport_size().width, colors, cx));

        #[cfg(target_os = "macos")]
        let history = history.on_action(cx.listener(
            |view, _: &crate::ui::shortcuts::QuitShortcut, _, cx| {
                view.quit_shortcut_fallback(cx);
            },
        ));
        #[cfg(target_os = "linux")]
        let history = history.when(
            matches!(
                window.window_decorations(),
                gpui::Decorations::Client { .. }
            ) && !window.is_maximized()
                && !window.is_fullscreen(),
            |history| history.children(crate::ui::window::frame::resize_edges()),
        );
        history
    }
}
