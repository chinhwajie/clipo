use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

use adw::{gdk, glib, gtk, prelude::*};
use gpui::{App, px};

use crate::core::{
    history::{EntryId, EntryKind, EntrySummary, HistoryService, Page},
    settings::{HistoryGeometry, SearchMode, Settings},
};

use super::geometry::{self, MIN_LIST_WIDTH};
use crate::ui::{
    gtk::window::{self, toolbar},
    search::{EditorState, HistoryKey, SearchCommand},
    window::WindowId,
};

use super::metadata::{
    COPY_TIME_LABELS, PREVIEW_FOOTER_SIDE_BY_SIDE, copy_time_values, entry_metadata,
};
use super::results::{HistoryResults, PageArrival, preview_image};

struct Panel {
    window: glib::WeakRef<adw::ApplicationWindow>,
    history: HistoryService,
    layout: Rc<Cell<HistoryGeometry>>,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    list_scroll: gtk::ScrolledWindow,
    status: gtk::Label,
    paned: gtk::Paned,
    list_pane: adw::Clamp,
    preview: adw::BreakpointBin,
    preview_footer: gtk::Box,
    preview_metadata: gtk::Label,
    copy_time_values: [gtk::Label; 2],
    text: gtk::Label,
    picture: gtk::Picture,
    results: RefCell<HistoryResults>,
    rebuilding_list: Cell<bool>,
    current_preview: Cell<Option<EntryId>>,
    preview_resize: Cell<Option<PreviewResize>>,
    mode: Cell<SearchMode>,
    copying: Cell<bool>,
    page_arrival: Cell<Option<PageArrival>>,
}

#[derive(Clone, Copy)]
struct PreviewResize {
    visible: bool,
    list_width: i32,
    target_width: i32,
    deadline: Instant,
}

pub(in crate::ui) fn show(cx: &mut App) {
    let settings = cx.global::<Settings>().clone();
    let geometry = geometry::current(cx);
    let initial_width =
        super::geometry::popup_width(geometry, settings.show_history_preview).as_f32() as i32;
    let window = window::create(cx, WindowId::History, initial_width, geometry.height as i32);
    window.set_size_request(MIN_LIST_WIDTH as i32, HistoryGeometry::MIN_HEIGHT as i32);
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .build();
    let search_controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    search_controls.set_hexpand(true);
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search history…")
        .hexpand(true)
        .build();
    search.set_width_chars(1);
    search_controls.append(&search);
    let toggle = gtk::ToggleButton::builder()
        .icon_name("view-dual-symbolic")
        .tooltip_text("Show preview")
        .active(settings.show_history_preview)
        .build();
    search_controls.append(&toggle);
    header.set_title_widget(Some(&search_controls));
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .build();
    list.add_css_class("navigation-sidebar");
    let list_scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_width(MIN_LIST_WIDTH as i32)
        .build();
    let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
    left.append(&list_scroll);
    let status = gtk::Label::builder().wrap(true).build();
    status.add_css_class("dim-label");
    left.append(&status);
    let text = gtk::Label::builder()
        .wrap(true)
        .selectable(true)
        .xalign(0.)
        .yalign(0.)
        .build();
    let picture = gtk::Picture::builder()
        .can_shrink(true)
        .visible(false)
        .build();
    let preview_content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    preview_content.set_margin_top(8);
    preview_content.set_margin_bottom(8);
    preview_content.set_margin_start(10);
    preview_content.set_margin_end(10);
    preview_content.append(&picture);
    preview_content.append(&text);
    let preview_scroll = gtk::ScrolledWindow::builder()
        .min_content_width(128)
        .child(&preview_content)
        .vexpand(true)
        .build();
    let preview_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    preview_box.append(&preview_scroll);
    let preview_footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    preview_footer.set_visible(false);
    preview_footer.set_margin_top(5);
    preview_footer.set_margin_bottom(8);
    preview_footer.set_margin_start(10);
    preview_footer.set_margin_end(10);
    let preview_metadata = gtk::Label::builder()
        .xalign(1.)
        .valign(gtk::Align::Start)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .hexpand(true)
        .build();
    preview_metadata.add_css_class("caption");
    preview_metadata.add_css_class("dim-label");
    let times = gtk::Grid::builder()
        .column_spacing(8)
        .row_spacing(2)
        .build();
    let time_values = std::array::from_fn(|index| {
        let label = gtk::Label::builder()
            .label(COPY_TIME_LABELS[index])
            .xalign(0.)
            .valign(gtk::Align::Start)
            .build();
        let value = gtk::Label::builder()
            .xalign(0.)
            .wrap(true)
            .hexpand(true)
            .build();
        for (column, field) in [&label, &value].into_iter().enumerate() {
            field.add_css_class("caption");
            field.add_css_class("dim-label");
            times.attach(field, column as i32, index as i32, 1, 1);
        }
        value
    });
    preview_footer.append(&times);
    preview_footer.append(&preview_metadata);
    preview_box.append(&preview_footer);
    let preview = adw::BreakpointBin::builder()
        .width_request(128)
        .height_request(1)
        .visible(settings.show_history_preview)
        .child(&preview_box)
        .build();
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        f64::from(PREVIEW_FOOTER_SIDE_BY_SIDE - 1),
        adw::LengthUnit::Px,
    ));
    narrow.add_setter(
        &preview_footer,
        "orientation",
        Some(&gtk::Orientation::Vertical.to_value()),
    );
    narrow.add_setter(&preview_footer, "spacing", Some(&2_i32.to_value()));
    narrow.add_setter(&preview_metadata, "xalign", Some(&0_f32.to_value()));
    preview.add_breakpoint(narrow);
    let width = super::geometry::popup_width(geometry, false).as_f32() as i32;
    let list_pane = adw::Clamp::builder()
        .maximum_size(i32::MAX)
        .tightening_threshold(i32::MAX)
        .child(&left)
        .build();
    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .start_child(&list_pane)
        .end_child(&preview)
        .position(width)
        .build();
    paned.set_shrink_start_child(false);
    paned.set_shrink_end_child(false);
    toolbar(&window, &header, &paned);

    let state = Rc::new(Panel {
        window: window.downgrade(),
        history: cx.global::<HistoryService>().clone(),
        layout: geometry::shared(cx),
        search,
        list,
        list_scroll,
        status,
        paned,
        list_pane,
        preview,
        preview_footer,
        preview_metadata,
        copy_time_values: time_values,
        text,
        picture,
        results: RefCell::default(),
        rebuilding_list: Cell::new(false),
        current_preview: Cell::new(None),
        preview_resize: Cell::new(None),
        mode: Cell::new(settings.search_mode),
        copying: Cell::new(false),
        page_arrival: Cell::new(None),
    });
    let view = Rc::downgrade(&state);
    state.search.connect_search_changed(move |_| {
        if let Some(state) = view.upgrade() {
            state.refresh();
        }
    });
    let view = Rc::downgrade(&state);
    state.search.connect_activate(move |_| {
        if let Some(state) = view.upgrade() {
            state.copy(state.list.selected_row().as_ref());
        }
    });
    let view = Rc::downgrade(&state);
    state.list.connect_row_selected(move |_, row| {
        if let Some(state) = view.upgrade().filter(|state| !state.rebuilding_list.get()) {
            state.page_arrival.set(None);
            if let Some((index, entry)) = state.entry(row) {
                state.results.borrow_mut().select(index, entry.id);
            } else {
                state.results.borrow_mut().deselect();
            }
            state.show_preview(row);
        }
    });
    let view = Rc::downgrade(&state);
    state.list.connect_row_activated(move |_, row| {
        if let Some(state) = view.upgrade() {
            state.copy(Some(row));
        }
    });
    let view = Rc::downgrade(&state);
    state.list_scroll.connect_edge_reached(move |_, edge| {
        if edge == gtk::PositionType::Bottom
            && let Some(state) = view.upgrade().filter(|state| !state.rebuilding_list.get())
        {
            state.query(true);
        }
    });
    let view = Rc::downgrade(&state);
    state
        .list_scroll
        .vadjustment()
        .connect_value_changed(move |adjustment| {
            if adjustment.value() > 0.
                && adjustment.upper() - adjustment.page_size() - adjustment.value() <= 1.
                && let Some(state) = view.upgrade().filter(|state| !state.rebuilding_list.get())
            {
                state.query(true);
            }
        });

    let keyboard = gtk::EventControllerKey::new();
    keyboard.set_propagation_phase(gtk::PropagationPhase::Capture);
    let view = Rc::downgrade(&state);
    let toggle_ref = toggle.downgrade();
    keyboard.connect_key_pressed(move |_, key, _, modifiers| {
        let Some(state) = view.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let focused = state
            .window
            .upgrade()
            .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window));
        let navigating = focused.is_some_and(|focus| {
            focus.is_ancestor(&state.search)
                || focus == state.search
                || focus.is_ancestor(&state.list)
                || focus == state.list
        });
        if key == gdk::Key::f && modifiers.contains(gdk::ModifierType::CONTROL_MASK) {
            state.search.grab_focus();
            return glib::Propagation::Stop;
        }
        let key = match key {
            gdk::Key::Down => HistoryKey::Down,
            gdk::Key::Up => HistoryKey::Up,
            gdk::Key::Left => HistoryKey::Left,
            gdk::Key::Right => HistoryKey::Right,
            _ => return glib::Propagation::Proceed,
        };
        let editing_modifiers = modifiers.intersection(
            gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::SHIFT_MASK
                | gdk::ModifierType::META_MASK
                | gdk::ModifierType::SUPER_MASK,
        );
        match key.command(|| EditorState {
            has_text: !state.search.text().is_empty(),
            modified: !modifiers.is_empty(),
            page_modifier: editing_modifiers == gdk::ModifierType::ALT_MASK,
            boundary_modifier: editing_modifiers == gdk::ModifierType::CONTROL_MASK,
        }) {
            Some(command @ (SearchCommand::Next | SearchCommand::Previous)) if navigating => {
                state.page_arrival.set(None);
                let down = command == SearchCommand::Next;
                let load_more = {
                    let results = state.results.borrow();
                    down && results.more() && results.at_end()
                };
                if load_more {
                    state.page_arrival.set(Some(PageArrival::NextRow));
                    state.query(true);
                    return glib::Propagation::Stop;
                }
                let target = {
                    let mut results = state.results.borrow_mut();
                    results.move_selection(if down { 1 } else { -1 });
                    results.selected_index()
                };
                if let Some(index) = target {
                    state.focus_row(index);
                }
            }
            Some(command @ (SearchCommand::NextPage | SearchCommand::PreviousPage)) => {
                state.page_arrival.set(None);
                let down = command == SearchCommand::NextPage;
                let page = state.current_page();
                let (target, more) = {
                    let results = state.results.borrow();
                    (results.page_target(page, down), results.more())
                };
                if let Some(index) = target {
                    state.focus_row(index);
                } else if down && more {
                    state.page_arrival.set(Some(PageArrival::NextPage));
                    state.query(true);
                }
            }
            Some(SearchCommand::FirstPage) => {
                state.page_arrival.set(None);
                state.focus_row(0);
                state.list_scroll.vadjustment().set_value(0.);
            }
            Some(SearchCommand::LastPage) => state.jump_to_last_page(),
            Some(command @ (SearchCommand::ShowPreview | SearchCommand::HidePreview)) => {
                if let Some(toggle) = toggle_ref.upgrade() {
                    toggle.set_active(command == SearchCommand::ShowPreview);
                }
            }
            _ => return glib::Propagation::Proceed,
        }
        glib::Propagation::Stop
    });
    window.add_controller(keyboard);

    let ctx = cx.to_async();
    let view = Rc::downgrade(&state);
    toggle.connect_toggled(move |toggle| {
        let show = toggle.is_active();
        if let Some(state) = view
            .upgrade()
            .filter(|state| state.preview_target() != show)
        {
            state.remember_geometry();
            ctx.update(|cx| {
                geometry::save(cx);
                if show != cx.global::<Settings>().show_history_preview {
                    cx.global_mut::<Settings>().show_history_preview = show;
                }
            });
        }
    });

    let view = Rc::downgrade(&state);
    let toggle_ref = toggle.downgrade();
    let preferences = cx.observe_global::<Settings>(move |cx| {
        let (Some(state), Some(toggle)) = (view.upgrade(), toggle_ref.upgrade()) else {
            return;
        };
        let settings = cx.global::<Settings>();
        let show = settings.show_history_preview;
        if state.preview_target() != show {
            state.resize_preview(show, state.layout.get());
            // The toggle's GTK signal can call into GPUI. Sync it outside the
            // settings observer and ignore stale callbacks after later clicks.
            let view = Rc::downgrade(&state);
            let toggle = toggle.downgrade();
            glib::idle_add_local_once(move || {
                if let (Some(state), Some(toggle)) = (view.upgrade(), toggle.upgrade())
                    && state.preview_target() == show
                {
                    toggle.set_active(show);
                }
            });
        }
        if state.mode.replace(settings.search_mode) != settings.search_mode {
            state.refresh();
        }
    });
    let view = Rc::downgrade(&state);
    let history = cx.observe_global::<HistoryService>(move |_| {
        if let Some(state) = view.upgrade() {
            state.refresh();
        }
    });
    let view = Rc::downgrade(&state);
    let app = cx.to_async();
    window.connect_close_request(move |_| {
        if let Some(state) = view.upgrade() {
            state.remember_geometry();
            let app = app.clone();
            // Settings/About may close History from a GPUI callback.
            glib::idle_add_local_once(move || app.update(geometry::save));
        }
        glib::Propagation::Proceed
    });
    let was_active = Cell::new(false);
    window.connect_is_active_notify(move |window| {
        if window.is_active() {
            was_active.set(true);
        } else if was_active.replace(false) {
            let window = window.downgrade();
            glib::idle_add_local_once(move || {
                if let Some(window) = window
                    .upgrade()
                    .filter(|window| window.is_visible() && !window.is_active())
                {
                    window.close();
                }
            });
        }
    });
    state.refresh();
    state.search.grab_focus();
    window.connect_destroy(move |_| {
        let _ = (&state, &preferences, &history);
    });
    window.present();
}

impl Panel {
    fn refresh(self: &Rc<Self>) {
        let snapshot = self.history.snapshot();
        if let Some(warning) = snapshot.warning {
            self.status.set_label(warning);
        } else if snapshot.checking {
            self.status.set_label("Checking clipboard…");
        } else if snapshot.pending > 0 {
            self.status.set_label("Saving clipboard history…");
        } else {
            self.status.set_label("");
        }
        if self.search.text().is_empty() {
            if self.results.borrow().matches_first_page(&snapshot.page) {
                return;
            }
            self.page_arrival.set(None);
            self.results.borrow_mut().request(String::new());
            self.apply(snapshot.page, false);
        } else {
            self.query(false);
        }
    }

    fn query(self: &Rc<Self>, append: bool) {
        let query = self.search.text().to_string();
        let (request, before) = {
            let mut results = self.results.borrow_mut();
            if append {
                let Some(request) = results.request_more(&query) else {
                    return;
                };
                (
                    request,
                    results
                        .rows()
                        .last()
                        .map_or(i64::MAX as u64, |entry| entry.copy_order),
                )
            } else {
                self.page_arrival.set(None);
                (results.request(query.clone()), i64::MAX as u64)
            }
        };
        let result = self.history.page(before, query, self.mode.get());
        let view = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let result = result.recv().await;
            let Some(view) = view.upgrade() else {
                return;
            };
            if !view.results.borrow_mut().complete(request) {
                return;
            }
            match result {
                Ok(Ok(page)) => view.apply(page, append),
                _ => {
                    view.page_arrival.set(None);
                    view.status.set_label("Could not load clipboard history.");
                }
            }
        });
    }

    fn apply(self: &Rc<Self>, page: Page, append: bool) {
        let start = if append {
            self.results.borrow().rows().len()
        } else {
            0
        };
        let selected = self
            .entry(self.list.selected_row().as_ref())
            .map(|(_, entry)| entry.id);
        let (target, empty) = {
            let mut results = self.results.borrow_mut();
            if append {
                results.append(page);
            } else {
                results.replace(page, selected);
            }
            (results.selected_index(), results.rows().is_empty())
        };

        self.rebuilding_list.set(true);
        if !append {
            while let Some(row) = self.list.first_child() {
                self.list.remove(&row);
            }
        }
        let results = self.results.borrow();
        for (index, entry) in results.rows().iter().enumerate().skip(start) {
            let icon = match entry.kind {
                EntryKind::Text => "text-x-generic-symbolic",
                EntryKind::Link => "insert-link-symbolic",
                EntryKind::Files => "folder-symbolic",
                EntryKind::Image => "image-x-generic-symbolic",
            };
            let row = gtk::ListBoxRow::new();
            let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            content.set_size_request(-1, 25);
            content.append(&gtk::Image::from_icon_name(icon));
            content.append(
                &gtk::Label::builder()
                    .label(entry.row_preview.as_ref())
                    .xalign(0.)
                    .single_line_mode(true)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .hexpand(true)
                    .build(),
            );
            row.set_child(Some(&content));
            self.list.append(&row);
            if let Ok(page) = results.page_starts().binary_search(&index) {
                let label = gtk::Label::new(Some(&format!("Page {}", page + 1)));
                label.set_xalign(0.);
                label.set_margin_start(8);
                label.set_margin_top(4);
                label.set_margin_bottom(4);
                label.add_css_class("caption");
                label.add_css_class("dim-label");
                row.set_header(Some(&label));
            }
        }
        let appended_rows = results.rows().len() > start;
        drop(results);
        self.rebuilding_list.set(false);
        if !append {
            let row = target.and_then(|index| self.list.row_at_index(index as i32));
            self.list.select_row(row.as_ref());
            self.show_preview(row.as_ref());
            if target == Some(0) {
                self.list_scroll.vadjustment().set_value(0.);
            }
        } else {
            match self.page_arrival.take() {
                Some(PageArrival::LastPage) => self.jump_to_last_page(),
                Some(PageArrival::NextRow | PageArrival::NextPage) if appended_rows => {
                    self.focus_row(start);
                }
                _ => {}
            }
        }
        if empty && self.status.label().is_empty() {
            self.status.set_label(if self.search.text().is_empty() {
                "No clipboard history yet."
            } else {
                "No matching copies."
            });
        }
    }

    fn jump_to_last_page(self: &Rc<Self>) {
        let (more, last) = {
            let results = self.results.borrow();
            (results.more(), results.page_starts().last().copied())
        };
        if more {
            self.page_arrival.set(Some(PageArrival::LastPage));
            self.query(true);
        } else if let Some(index) = last {
            self.focus_row(index);
        }
    }

    fn focus_row(&self, index: usize) {
        if let Some(row) = self.list.row_at_index(index as i32) {
            self.list.select_row(Some(&row));
            row.grab_focus();
        }
    }

    fn current_page(&self) -> usize {
        let scroll = self.list_scroll.vadjustment();
        let top = scroll.value();
        let results = self.results.borrow();
        if let Some(row) = self.list.selected_row() {
            let bounds = row.allocation();
            if f64::from(bounds.y()) < top + scroll.page_size()
                && f64::from(bounds.y() + bounds.height()) > top
            {
                return results.page_index(row.index() as usize);
            }
        }
        results
            .page_starts()
            .iter()
            .take_while(|&&start| {
                self.list
                    .row_at_index(start as i32)
                    .and_then(|row| row.header())
                    .is_some_and(|header| f64::from(header.allocation().y()) <= top)
            })
            .count()
            .saturating_sub(1)
    }

    fn entry(&self, row: Option<&gtk::ListBoxRow>) -> Option<(usize, EntrySummary)> {
        let index = usize::try_from(row?.index()).ok()?;
        let entry = self.results.borrow().rows().get(index)?.clone();
        Some((index, entry))
    }

    fn preview_target(&self) -> bool {
        self.preview_resize
            .get()
            .map_or_else(|| self.preview.is_visible(), |resize| resize.visible)
    }

    fn resize_preview(self: &Rc<Self>, visible: bool, geometry: HistoryGeometry) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let previous = self.preview_resize.get();
        let list_width = previous.map_or_else(
            || {
                let allocated = self.list_pane.width();
                if allocated > 0 {
                    allocated
                } else {
                    super::geometry::popup_width(geometry, false).as_f32() as i32
                }
            },
            |resize| resize.list_width,
        );
        let target_width = geometry::preview_target_width(geometry, visible, px(list_width as f32))
            .as_f32() as i32;
        self.preview_resize.set(Some(PreviewResize {
            visible,
            list_width,
            target_width,
            deadline: Instant::now() + geometry::PREVIEW_RESIZE_TIMEOUT,
        }));

        // Freeze the list while the compositor negotiates the new width.
        // Hide the preview before shrinking, and reveal it only after growing.
        window.add_css_class("resizing-preview");
        self.list_pane.set_maximum_size(list_width);
        self.list_pane.set_tightening_threshold(list_width);
        self.list_pane.set_width_request(list_width);
        self.list_pane.set_halign(gtk::Align::Start);
        if !visible {
            self.preview.set_visible(false);
        }
        let height = window.height();
        window.set_default_size(
            target_width,
            if height > 0 {
                height
            } else {
                geometry.height as i32
            },
        );

        if visible && !self.preview.is_visible() {
            self.current_preview.set(None);
            self.show_preview(self.list.selected_row().as_ref());
        }

        if previous.is_none() {
            let view = Rc::downgrade(self);
            window.add_tick_callback(move |window, _| {
                let Some(view) = view.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let Some(resize) = view.preview_resize.get() else {
                    return glib::ControlFlow::Break;
                };
                if window.width() != resize.target_width && Instant::now() < resize.deadline {
                    return glib::ControlFlow::Continue;
                }

                if resize.visible {
                    view.paned.set_position(resize.list_width);
                    view.preview.set_visible(true);
                }
                view.list_pane.set_width_request(-1);
                view.list_pane.set_halign(gtk::Align::Fill);
                view.list_pane.set_maximum_size(i32::MAX);
                view.list_pane.set_tightening_threshold(i32::MAX);
                window.remove_css_class("resizing-preview");
                view.preview_resize.set(None);
                glib::ControlFlow::Break
            });
        }
    }

    fn show_preview(self: &Rc<Self>, row: Option<&gtk::ListBoxRow>) {
        let entry = self.entry(row).map(|(_, entry)| entry);
        // Recopied items can keep their ID and image while their latest time changes.
        if let Some(entry) = &entry {
            self.preview_metadata.set_label(&entry_metadata(entry));
            for (label, value) in self.copy_time_values.iter().zip(copy_time_values(entry)) {
                label.set_label(&value);
            }
        }
        self.preview_footer.set_visible(entry.is_some());
        let id = entry.as_ref().map(|entry| entry.id);
        if self.current_preview.replace(id) == id {
            return;
        }
        self.picture.set_paintable(None::<&gdk::Paintable>);
        self.picture.set_visible(false);
        let Some(entry) = entry else {
            self.text.set_label("");
            return;
        };
        let Some(image_id) = preview_image(Some(&entry), self.preview_target()) else {
            self.text.set_label(&entry.preview);
            return;
        };
        self.text.set_label("");
        let result = self.history.thumbnail(image_id);
        let view = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let image = result.recv().await;
            if let Some(view) = view
                .upgrade()
                .filter(|view| view.current_preview.get() == id)
            {
                if let Ok(Ok(image)) = image {
                    let (width, height) = image.dimensions();
                    let bytes = glib::Bytes::from_owned(image.into_raw());
                    let texture = gdk::MemoryTexture::new(
                        width as i32,
                        height as i32,
                        gdk::MemoryFormat::R8g8b8a8,
                        &bytes,
                        width as usize * 4,
                    );
                    view.picture.set_paintable(Some(&texture));
                    view.picture.set_visible(true);
                }
                view.text.set_label(&entry.preview);
            }
        });
    }

    fn copy(self: &Rc<Self>, row: Option<&gtk::ListBoxRow>) {
        if !self.results.borrow().copy_allowed(
            self.search.text().as_str(),
            self.history.snapshot().checking,
            self.copying.get(),
        ) {
            return;
        }
        let Some((_, entry)) = self.entry(row) else {
            return;
        };
        self.copying.set(true);
        let result = self.history.copy(entry.id);
        let view = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let result = result.recv().await.unwrap_or(Err("Clipboard unavailable"));
            if let Some(view) = view.upgrade() {
                view.copying.set(false);
                match result {
                    Ok(()) => {
                        if let Some(window) = view.window.upgrade() {
                            window.close();
                        }
                    }
                    Err(message) => view.status.set_label(message),
                }
            }
        });
    }

    fn remember_geometry(&self) {
        if let Some(window) = self.window.upgrade()
            && let Some(sample) = GeometrySample::from_window(window.upcast_ref(), &self.paned)
        {
            sample.remember(&self.layout);
        }
    }
}

pub(in crate::ui) fn remember_open_geometry(cx: &App) {
    let Some(window) = window::find(cx, WindowId::History) else {
        return;
    };
    let pane = window
        .clone()
        .downcast::<adw::ApplicationWindow>()
        .ok()
        .and_then(|window| window.content()?.downcast::<adw::ToolbarView>().ok())
        .and_then(|toolbar| toolbar.content()?.downcast::<gtk::Paned>().ok());
    if let Some(sample) = pane.and_then(|pane| GeometrySample::from_window(&window, &pane)) {
        sample.remember(&geometry::shared(cx));
    }
}

struct GeometrySample {
    width: i32,
    height: i32,
    split: i32,
    preview: bool,
}

impl GeometrySample {
    fn from_window(window: &gtk::Window, pane: &gtk::Paned) -> Option<Self> {
        if window.has_css_class("resizing-preview") {
            return None;
        }
        let (width, height) = (window.width(), window.height());
        (width > 0 && height > 0).then(|| Self {
            width,
            height,
            split: pane.position(),
            preview: pane.end_child().is_some_and(|child| child.is_visible()),
        })
    }

    fn remember(self, layout: &Cell<HistoryGeometry>) {
        let mut geometry = layout.get();
        let width = px(self.width as f32);
        geometry::remember_resize(&mut geometry, width, self.preview);
        if self.preview {
            geometry.split_permille =
                super::geometry::split_for_width(width, px(self.split as f32));
        }
        geometry.height =
            (self.height as u32).clamp(HistoryGeometry::MIN_HEIGHT, HistoryGeometry::MAX_DIMENSION);
        layout.set(geometry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_history_window_geometry_is_used_when_the_app_saves() {
        gpui_platform::headless().run(|cx| {
            cx.set_global(Settings::default());
            geometry::initialize(cx);

            let layout = geometry::shared(cx);
            GeometrySample {
                width: 800,
                height: 510,
                split: 450,
                preview: true,
            }
            .remember(&layout);
            drop(layout);

            geometry::save(cx);
            let saved = cx.global::<Settings>().history_geometry;
            assert_eq!(saved.width, 800);
            assert_eq!(saved.height, 510);
            assert_eq!(
                saved.split_permille,
                geometry::split_for_width(px(800.), px(450.))
            );
            cx.spawn(async |cx| cx.update(|cx| cx.quit())).detach();
        });
    }
}
