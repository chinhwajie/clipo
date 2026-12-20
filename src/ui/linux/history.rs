use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::{gdk, glib, gtk, prelude::*};
use gpui::{App, px};

use crate::core::{
    history::{EntryId, EntryKind, EntrySummary, HistoryService, Page},
    settings::{HistoryGeometry, SearchMode, Settings},
};

use super::{edit, toolbar, window};
use crate::ui::history::geometry::MIN_LIST_WIDTH;

struct Panel {
    window: glib::WeakRef<adw::ApplicationWindow>,
    history: HistoryService,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    more: gtk::Button,
    status: gtk::Label,
    paned: gtk::Paned,
    list_pane: adw::Clamp,
    preview: gtk::ScrolledWindow,
    text: gtk::Label,
    picture: gtk::Picture,
    entries: RefCell<Vec<EntrySummary>>,
    current_preview: Cell<Option<EntryId>>,
    preview_resize: Cell<Option<PreviewResize>>,
    mode: Cell<SearchMode>,
    request: Cell<u64>,
    searching: Cell<bool>,
    copying: Cell<bool>,
    snapshot_key: Cell<Option<(Option<EntryId>, Option<EntryId>, usize)>>,
    issued_query: RefCell<String>,
}

#[derive(Clone, Copy)]
struct PreviewResize {
    visible: bool,
    list_width: i32,
    target_width: i32,
    deadline: Instant,
}

pub(super) fn show(cx: &mut App) {
    let settings = cx.global::<Settings>().clone();
    let geometry = settings.history_geometry;
    let initial_width =
        super::super::history::geometry::popup_width(geometry, settings.show_history_preview)
            .as_f32() as i32;
    let window = window(
        cx,
        "history",
        "Clipboard History",
        initial_width,
        geometry.height as i32,
    );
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
    let more = gtk::Button::with_label("Load More");
    more.set_visible(false);
    left.append(&more);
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
    preview_content.append(&text);
    preview_content.append(&picture);
    let preview = gtk::ScrolledWindow::builder()
        .min_content_width(128)
        .child(&preview_content)
        .visible(settings.show_history_preview)
        .build();
    let width = super::super::history::geometry::popup_width(geometry, false).as_f32() as i32;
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
        search,
        list,
        more,
        status,
        paned,
        list_pane,
        preview,
        text,
        picture,
        entries: RefCell::new(Vec::new()),
        current_preview: Cell::new(None),
        preview_resize: Cell::new(None),
        mode: Cell::new(settings.search_mode),
        request: Cell::new(0),
        searching: Cell::new(false),
        copying: Cell::new(false),
        snapshot_key: Cell::new(None),
        issued_query: RefCell::new(String::new()),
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
        if let Some(state) = view.upgrade() {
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
    state.more.connect_clicked(move |_| {
        if let Some(state) = view.upgrade() {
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
        let search_focused = state
            .window
            .upgrade()
            .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
            .is_some_and(|focus| focus.is_ancestor(&state.search) || focus == state.search);
        match key {
            gdk::Key::f if modifiers.contains(gdk::ModifierType::CONTROL_MASK) => {
                state.search.grab_focus();
            }
            gdk::Key::Down | gdk::Key::Up if search_focused => {
                let current = state.list.selected_row().map_or(-1, |row| row.index());
                let end = state.entries.borrow().len().saturating_sub(1) as i32;
                let target = (current + if key == gdk::Key::Down { 1 } else { -1 }).clamp(0, end);
                if let Some(row) = state.list.row_at_index(target) {
                    state.list.select_row(Some(&row));
                    row.grab_focus();
                }
            }
            gdk::Key::Left | gdk::Key::Right
                if state.search.text().is_empty() && modifiers.is_empty() =>
            {
                if let Some(toggle) = toggle_ref.upgrade() {
                    toggle.set_active(key == gdk::Key::Right);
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
            let geometry = state.geometry();
            edit(&ctx, |settings| {
                if show != settings.show_history_preview {
                    if let Some(geometry) = geometry {
                        geometry.save(settings);
                    }
                    settings.show_history_preview = show;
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
            state.resize_preview(show, settings.history_geometry);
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
        if let Some(geometry) = view.upgrade().and_then(|state| state.geometry()) {
            let app = app.clone();
            // Settings/About may close History from a GPUI callback.
            glib::idle_add_local_once(move || edit(&app, |settings| geometry.save(settings)));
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
            let key = (
                snapshot.page.rows.first().map(|entry| entry.id),
                snapshot.page.rows.last().map(|entry| entry.id),
                snapshot.page.rows.len(),
            );
            if self.snapshot_key.replace(Some(key)) == Some(key)
                && self.issued_query.borrow().is_empty()
            {
                return;
            }
            self.issued_query.borrow_mut().clear();
            self.request.set(self.request.get() + 1);
            self.searching.set(false);
            self.apply(snapshot.page, false);
        } else {
            self.snapshot_key.set(None);
            self.query(false);
        }
    }

    fn query(self: &Rc<Self>, append: bool) {
        if append && self.searching.get() {
            return;
        }
        self.searching.set(true);
        self.more.set_sensitive(false);
        let request = self.request.get() + 1;
        self.request.set(request);
        let before = if append {
            self.entries
                .borrow()
                .last()
                .map_or(i64::MAX as u64, |entry| entry.copy_order)
        } else {
            i64::MAX as u64
        };
        let query = self.search.text().to_string();
        self.issued_query.replace(query.clone());
        let result = self.history.page(before, query, self.mode.get());
        let view = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let result = result.recv().await;
            if let Some(view) = view.upgrade().filter(|view| view.request.get() == request) {
                view.searching.set(false);
                view.more.set_sensitive(true);
                match result {
                    Ok(Ok(page)) => view.apply(page, append),
                    _ => view.status.set_label("Could not load clipboard history."),
                }
            }
        });
    }

    fn apply(&self, page: Page, append: bool) {
        let selected = self
            .entry(self.list.selected_row().as_ref())
            .map(|entry| entry.id);
        if !append {
            while let Some(row) = self.list.first_child() {
                self.list.remove(&row);
            }
            self.entries.borrow_mut().clear();
        }
        for entry in page.rows {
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
            self.entries.borrow_mut().push(entry);
            self.list.append(&row);
        }
        if !append {
            let index = self
                .entries
                .borrow()
                .iter()
                .position(|entry| Some(entry.id) == selected)
                .unwrap_or(0);
            self.list
                .select_row(self.list.row_at_index(index as i32).as_ref());
        }
        self.more.set_visible(page.more);
        self.more.set_sensitive(true);
        if self.entries.borrow().is_empty() && self.status.label().is_empty() {
            self.status.set_label(if self.search.text().is_empty() {
                "No clipboard history yet."
            } else {
                "No matching copies."
            });
        }
    }

    fn entry(&self, row: Option<&gtk::ListBoxRow>) -> Option<EntrySummary> {
        self.entries
            .borrow()
            .get(usize::try_from(row?.index()).ok()?)
            .cloned()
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
                    super::super::history::geometry::popup_width(geometry, false).as_f32() as i32
                }
            },
            |resize| resize.list_width,
        );
        let target_width = if visible {
            geometry.width as i32
        } else {
            list_width
        };
        self.preview_resize.set(Some(PreviewResize {
            visible,
            list_width,
            target_width,
            deadline: Instant::now() + Duration::from_millis(300),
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
        let entry = self.entry(row);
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
        self.text.set_label(&entry.preview);
        if entry.kind != EntryKind::Image || !self.preview_target() {
            return;
        }
        let result = self.history.thumbnail(entry.id);
        let view = Rc::downgrade(self);
        glib::MainContext::default().spawn_local(async move {
            let Ok(Ok(image)) = result.recv().await else {
                return;
            };
            if let Some(view) = view
                .upgrade()
                .filter(|view| view.current_preview.get() == id)
            {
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
        });
    }

    fn copy(self: &Rc<Self>, row: Option<&gtk::ListBoxRow>) {
        if self.searching.get()
            || self.copying.get()
            || self.issued_query.borrow().as_str() != self.search.text().as_str()
            || self.history.snapshot().checking
        {
            return;
        }
        let Some(entry) = self.entry(row) else {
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

    fn geometry(&self) -> Option<Geometry> {
        let window = self.window.upgrade()?;
        Geometry::from_window(window.upcast_ref(), &self.paned)
    }
}

pub(super) struct Geometry {
    width: i32,
    height: i32,
    split: i32,
    preview: bool,
}

impl Geometry {
    pub(super) fn from_window(window: &gtk::Window, pane: &gtk::Paned) -> Option<Self> {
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

    pub(super) fn save(&self, settings: &mut Settings) {
        let geometry = &mut settings.history_geometry;
        let width = px(self.width as f32);
        super::super::history::geometry::remember_resize(geometry, width, self.preview);
        if self.preview {
            geometry.split_permille =
                super::super::history::geometry::split_for_width(width, px(self.split as f32));
        }
        geometry.height = (self.height as u32).clamp(HistoryGeometry::MIN_HEIGHT, 16_384);
    }
}
