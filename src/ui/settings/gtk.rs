use std::cell::Cell;
use std::rc::Rc;

use adw::{gdk, glib, gtk, prelude::*};
use gpui::{App, AsyncApp};

use crate::{
    core::{
        history::HistoryService,
        settings::{MIB, SearchMode, Settings, StorageLimit, ThemeMode},
    },
    platform::desktop::{gtk_taskbar_icon, taskbar_icon},
};

use crate::ui::{
    gtk::{
        application_icon, edit,
        window::{self, toolbar},
    },
    shortcuts::{self, ShortcutRecording},
    updates::gtk::update_controls,
    window::WindowId,
};

use super::preferences::{CaptureKind, Section, storage_title};

pub(in crate::ui) fn show(cx: &mut App) {
    let window = window::create(cx, WindowId::Settings, 730, 456);
    window.set_size_request(630, 354);
    let settings = cx.global::<Settings>().clone();
    let app = cx.to_async();
    let stack = gtk::Stack::builder()
        .hexpand(true)
        .vexpand(true)
        .vhomogeneous(false)
        .build();
    let general = adw::PreferencesPage::new();
    let behavior = adw::PreferencesGroup::new();
    general.add(&behavior);
    behavior.add(&choices(
        "Appearance",
        &["Follow System", "Light", "Dark"],
        match settings.theme {
            ThemeMode::FollowSystem => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        },
        &app,
        |settings, selected| {
            settings.theme = [ThemeMode::FollowSystem, ThemeMode::Light, ThemeMode::Dark][selected]
        },
    ));
    if let Some(control) = gtk_taskbar_icon::control(window.upcast_ref()) {
        let row = adw::SwitchRow::builder()
            .title(control.label)
            .subtitle(control.help)
            .active(settings.hide_taskbar_icon)
            .build();
        let synchronizing = Rc::new(Cell::new(false));
        let cb_sync = synchronizing.clone();
        let weak_window = window.downgrade();
        let async_app = app.clone();
        row.connect_active_notify(move |_| {
            if !cb_sync.get()
                && let Some(window) = weak_window.upgrade()
            {
                async_app.update(|cx| gtk_taskbar_icon::toggle(window.upcast_ref(), cx));
            }
        });
        let row_ref = row.downgrade();
        let subscription = cx.observe_global::<taskbar_icon::TaskbarIconState>(move |cx| {
            if let Some(row) = row_ref.upgrade() {
                synchronizing.set(true);
                row.set_sensitive(!taskbar_icon::pending(cx));
                row.set_active(cx.global::<Settings>().hide_taskbar_icon);
                row.set_subtitle(taskbar_icon::error(cx).unwrap_or(control.help));
                synchronizing.set(false);
            }
        });
        row.connect_destroy(move |_| {
            let _ = &subscription;
        });
        behavior.add(&row);
    }
    behavior.add(&switch(
        "Show history preview",
        "Show a preview beside the history list.",
        settings.show_history_preview,
        &app,
        |s, enabled| s.show_history_preview = enabled,
    ));
    behavior.add(&choices(
        "Search matching",
        &["Contains", "Starts With"],
        u32::from(matches!(settings.search_mode, SearchMode::StartsWith)),
        &app,
        |s, selected| s.search_mode = [SearchMode::Contains, SearchMode::StartsWith][selected],
    ));
    add_shortcut(&window, &behavior, &settings, &app);

    let capture = adw::PreferencesPage::new();
    let types = adw::PreferencesGroup::new();
    for kind in CaptureKind::ALL {
        let (title, help) = match kind {
            CaptureKind::Text => ("Text and links", "Keep copied text and web addresses."),
            CaptureKind::Images => ("Images", "Keep screenshots and copied images."),
            CaptureKind::Files => ("Files", "Keep references to copied files and folders."),
        };
        types.add(&switch(
            title,
            help,
            kind.enabled(&settings),
            &app,
            move |settings, enabled| {
                kind.set_enabled(settings, enabled);
            },
        ));
    }
    capture.add(&types);

    let storage = adw::PreferencesPage::new();
    let limits = adw::PreferencesGroup::builder()
        .title("Storage Limits")
        .description("Lower limits remove the oldest saved copies first.")
        .build();
    let usage = adw::ActionRow::builder().title("Saved history").build();
    let update_usage = |row: &adw::ActionRow, cx: &App| {
        let snapshot = cx.global::<HistoryService>().snapshot();
        row.set_subtitle(&format!(
            "{} items · {:.2} MiB saved · {:.2} MiB pending",
            snapshot.saved.count,
            snapshot.saved.bytes as f64 / MIB as f64,
            snapshot.buffered as f64 / MIB as f64
        ));
    };
    update_usage(&usage, cx);
    let usage_ref = usage.downgrade();
    let subscription = cx.observe_global::<HistoryService>(move |cx| {
        if let Some(row) = usage_ref.upgrade() {
            update_usage(&row, cx);
        }
    });
    usage.connect_destroy(move |_| {
        let _ = &subscription;
    });
    limits.add(&usage);
    for option in StorageLimit::ALL {
        limits.add(&limit(option, &settings, &app));
    }
    storage.add(&limits);

    let updates = adw::PreferencesPage::new();
    let checks = adw::PreferencesGroup::new();
    checks.add(&switch(
        "Check automatically",
        "Check for new versions in the background.",
        settings.auto_check_updates,
        &app,
        |s, enabled| s.auto_check_updates = enabled,
    ));
    checks.add(&update_controls(cx, None));
    updates.add(&checks);
    stack.add_titled(
        &general,
        Some(Section::General.name()),
        Section::General.title(),
    );
    stack.add_titled(
        &capture,
        Some(Section::Capture.name()),
        Section::Capture.title(),
    );
    stack.add_titled(
        &storage,
        Some(Section::Storage.name()),
        Section::Storage.title(),
    );
    stack.add_titled(
        &updates,
        Some(Section::Updates.name()),
        Section::Updates.title(),
    );

    let navigation = gtk::ListBox::new();
    navigation.add_css_class("navigation-sidebar");
    navigation.set_selection_mode(gtk::SelectionMode::Single);
    navigation.set_size_request(148, -1);
    for page in Section::ALL {
        let icon = match page {
            Section::General => "preferences-system-symbolic",
            Section::Capture => "edit-paste-symbolic",
            Section::Storage => "drive-harddisk-symbolic",
            Section::Updates => "software-update-available-symbolic",
        };
        let item = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        item.set_size_request(-1, 28);
        item.append(&gtk::Image::from_icon_name(icon));
        item.append(&gtk::Label::new(Some(page.title())));
        navigation.append(&item);
    }
    navigation.select_row(navigation.row_at_index(0).as_ref());
    let heading = gtk::Label::builder()
        .label(Section::General.title())
        .xalign(0.)
        .build();
    heading.add_css_class("title-2");
    heading.set_margin_top(16);
    heading.set_margin_start(36);
    let active = stack.clone();
    let section = heading.clone();
    navigation.connect_row_selected(move |_, row| {
        if let Some(page) = row.and_then(|row| Section::ALL.get(row.index() as usize)) {
            active.set_visible_child_name(page.name());
            section.set_label(page.title());
        }
    });

    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    brand.set_margin_top(12);
    brand.set_margin_bottom(6);
    brand.set_margin_start(12);
    brand.append(&application_icon(24));
    brand.append(&gtk::Label::new(Some("Clipo")));
    sidebar.append(&brand);
    sidebar.append(&navigation);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&heading);
    content.append(&stack);
    let layout = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    layout.append(&sidebar);
    layout.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    layout.append(&content);
    toolbar(&window, &adw::HeaderBar::new(), &layout);
    window.present();
}

fn switch(
    title: &str,
    help: &str,
    active: bool,
    app: &AsyncApp,
    update: impl Fn(&mut Settings, bool) + 'static,
) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .subtitle(help)
        .active(active)
        .build();
    let app = app.clone();
    row.connect_active_notify(move |row| edit(&app, |settings| update(settings, row.is_active())));
    row
}

fn choices(
    title: &str,
    labels: &[&str],
    selected: u32,
    app: &AsyncApp,
    update: fn(&mut Settings, usize),
) -> adw::ComboRow {
    let row = adw::ComboRow::builder()
        .title(title)
        .model(&gtk::StringList::new(labels))
        .selected(selected)
        .build();
    let app = app.clone();
    let count = labels.len();
    row.connect_selected_notify(move |row| {
        let selected = row.selected() as usize;
        if selected < count {
            edit(&app, |settings| update(settings, selected));
        }
    });
    row
}

fn limit(option: StorageLimit, settings: &Settings, app: &AsyncApp) -> adw::ActionRow {
    let input = gtk::SpinButton::with_range(StorageLimit::MIN as f64, option.max() as f64, 1.);
    input.set_value(option.get(settings) as f64);
    input.set_valign(gtk::Align::Center);
    let name = storage_title(option);
    let title = match option {
        StorageLimit::Entries => name.to_owned(),
        _ => format!("{name} (MiB)"),
    };
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&input);
    row.set_activatable_widget(Some(&input));
    let app = app.clone();
    input.connect_value_changed(move |input| {
        edit(&app, |settings| {
            option.set(settings, input.value_as_int() as usize)
        });
    });
    row
}

fn add_shortcut(
    window: &adw::ApplicationWindow,
    group: &adw::PreferencesGroup,
    settings: &Settings,
    app: &AsyncApp,
) {
    let row = adw::ActionRow::builder().title("Open Clipo").build();
    let record = gtk::Button::with_label(settings.history_shortcut.as_deref().unwrap_or("Record"));
    let clear = gtk::Button::with_label("Clear");
    record.set_valign(gtk::Align::Center);
    clear.set_valign(gtk::Align::Center);
    row.add_suffix(&record);
    row.add_suffix(&clear);
    group.add(&row);
    let recording = Rc::new(Cell::new(ShortcutRecording::Idle));
    let active = recording.clone();
    record.connect_clicked(move |button| {
        active.set(ShortcutRecording::Waiting);
        button.set_label("Press shortcut…");
    });
    let clear_recording = recording.clone();
    let listener = gtk::EventControllerKey::new();
    listener.set_propagation_phase(gtk::PropagationPhase::Capture);
    let button = record.downgrade();
    let context = app.clone();
    listener.connect_key_pressed(move |_, key, _, modifiers| {
        if !recording.get().is_active() {
            return glib::Propagation::Proceed;
        }
        let Some(button) = button.upgrade() else {
            return glib::Propagation::Proceed;
        };
        context.update(|cx| {
            let mut state = recording.get();
            state.handle_key(
                key == gdk::Key::Escape,
                || shortcuts::gtk::binding(key, modifiers),
                cx,
            );
            recording.set(state);
            match state {
                ShortcutRecording::Idle => button.set_label(
                    cx.global::<Settings>()
                        .history_shortcut
                        .as_deref()
                        .unwrap_or("Record"),
                ),
                ShortcutRecording::Rejected => button.set_label("Unavailable. Try another."),
                ShortcutRecording::Waiting => {}
            }
        });
        glib::Propagation::Stop
    });
    window.add_controller(listener);
    let context = app.clone();
    clear.connect_clicked(move |_| {
        context.update(|cx| {
            if shortcuts::change_history_shortcut(None, cx).is_ok() {
                clear_recording.set(ShortcutRecording::Idle);
                record.set_label("Record");
            }
        });
    });
}
