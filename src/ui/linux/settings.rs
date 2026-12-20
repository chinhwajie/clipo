use std::cell::Cell;
use std::rc::Rc;

use adw::{gdk, glib, gtk, prelude::*};
use gpui::{App, AsyncApp};

use crate::{
    core::{
        history::HistoryService,
        settings::{MIB, SearchMode, Settings, ThemeMode},
    },
    platform::desktop::{gtk_taskbar_icon, taskbar_icon},
};

use super::{application_icon, edit, shortcuts, toolbar, update_controls, window};

pub(super) fn show(cx: &mut App) {
    let window = window(cx, "settings", "Clipo Settings", 730, 456);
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
            if !cb_sync.get() {
                if let Some(window) = weak_window.upgrade() {
                    async_app.update(|cx| gtk_taskbar_icon::toggle(window.upcast_ref(), cx));
                }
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
    stack.add_titled(&general, Some("general"), "General");

    let capture = adw::PreferencesPage::new();
    let types = adw::PreferencesGroup::new();
    types.add(&switch(
        "Text and links",
        "Keep copied text and web addresses.",
        settings.save_text,
        &app,
        |s, enabled| s.save_text = enabled,
    ));
    types.add(&switch(
        "Images",
        "Keep screenshots and copied images.",
        settings.save_images,
        &app,
        |s, enabled| s.save_images = enabled,
    ));
    types.add(&switch(
        "Files",
        "Keep references to copied files and folders.",
        settings.save_files,
        &app,
        |s, enabled| s.save_files = enabled,
    ));
    capture.add(&types);
    stack.add_titled(&capture, Some("capture"), "Capture");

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
    limits.add(&limit(
        "Write buffer (MiB)",
        settings.buffer_mib,
        64,
        &app,
        |s, value| s.buffer_mib = value,
    ));
    limits.add(&limit(
        "Saved content (MiB)",
        settings.storage_mib,
        4096,
        &app,
        |s, value| s.storage_mib = value,
    ));
    limits.add(&limit(
        "History length",
        settings.max_entries,
        50_000,
        &app,
        |s, value| s.max_entries = value,
    ));
    storage.add(&limits);
    stack.add_titled(&storage, Some("storage"), "Storage");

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
    stack.add_titled(&updates, Some("updates"), "Updates");

    let navigation = gtk::ListBox::new();
    navigation.add_css_class("navigation-sidebar");
    navigation.set_selection_mode(gtk::SelectionMode::Single);
    navigation.set_size_request(148, -1);
    let pages = [
        ("general", "General", "preferences-system-symbolic"),
        ("capture", "Capture", "edit-paste-symbolic"),
        ("storage", "Storage", "drive-harddisk-symbolic"),
        ("updates", "Updates", "software-update-available-symbolic"),
    ];
    for (_, title, icon) in pages {
        let item = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        item.set_size_request(-1, 28);
        item.append(&gtk::Image::from_icon_name(icon));
        item.append(&gtk::Label::new(Some(title)));
        navigation.append(&item);
    }
    navigation.select_row(navigation.row_at_index(0).as_ref());
    let heading = gtk::Label::builder().label("General").xalign(0.).build();
    heading.add_css_class("title-2");
    heading.set_margin_top(16);
    heading.set_margin_start(36);
    let active = stack.clone();
    let section = heading.clone();
    navigation.connect_row_selected(move |_, row| {
        if let Some((page, title, _)) = row.and_then(|row| pages.get(row.index() as usize)) {
            active.set_visible_child_name(page);
            section.set_label(title);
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
    update: fn(&mut Settings, bool),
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

fn limit(
    title: &str,
    value: usize,
    maximum: usize,
    app: &AsyncApp,
    update: fn(&mut Settings, usize),
) -> adw::ActionRow {
    let input = gtk::SpinButton::with_range(1., maximum as f64, 1.);
    input.set_value(value as f64);
    input.set_valign(gtk::Align::Center);
    let row = adw::ActionRow::builder().title(title).build();
    row.add_suffix(&input);
    row.set_activatable_widget(Some(&input));
    let app = app.clone();
    input.connect_value_changed(move |input| {
        edit(&app, |settings| {
            update(settings, input.value_as_int() as usize)
        })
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
    let recording = Rc::new(Cell::new(false));
    let active = recording.clone();
    record.connect_clicked(move |button| {
        active.set(true);
        button.set_label("Press shortcut…");
    });
    let listener = gtk::EventControllerKey::new();
    listener.set_propagation_phase(gtk::PropagationPhase::Capture);
    let button = record.downgrade();
    let context = app.clone();
    listener.connect_key_pressed(move |_, key, _, modifiers| {
        if !recording.get() {
            return glib::Propagation::Proceed;
        }
        let Some(button) = button.upgrade() else {
            return glib::Propagation::Proceed;
        };
        context.update(|cx| {
            if key == gdk::Key::Escape {
                recording.set(false);
                button.set_label(
                    cx.global::<Settings>()
                        .history_shortcut
                        .as_deref()
                        .unwrap_or("Record"),
                );
            } else if let Some(binding) = shortcut(key, modifiers) {
                match shortcuts::change_history_shortcut(Some(binding.clone()), cx) {
                    Ok(()) => {
                        recording.set(false);
                        button.set_label(&binding);
                    }
                    Err(_) => button.set_label("Unavailable. Try another."),
                }
            }
        });
        glib::Propagation::Stop
    });
    window.add_controller(listener);
    let context = app.clone();
    clear.connect_clicked(move |_| {
        context.update(|cx| {
            if shortcuts::change_history_shortcut(None, cx).is_ok() {
                record.set_label("Record");
            }
        });
    });
}

pub(super) fn shortcut(key: gdk::Key, modifiers: gdk::ModifierType) -> Option<String> {
    let mut parts = Vec::new();
    for (mask, name) in [
        (gdk::ModifierType::CONTROL_MASK, "ctrl"),
        (gdk::ModifierType::ALT_MASK, "alt"),
        (gdk::ModifierType::SHIFT_MASK, "shift"),
        (gdk::ModifierType::SUPER_MASK, "super"),
    ] {
        if modifiers.contains(mask) {
            parts.push(name);
        }
    }
    if !parts
        .iter()
        .any(|part| matches!(*part, "ctrl" | "alt" | "super"))
    {
        return None;
    }
    let key = key.to_lower();
    let key_name = key
        .to_unicode()
        .filter(|ch| !ch.is_control())
        .map(|ch| {
            if ch == ' ' {
                "space".to_owned()
            } else {
                ch.to_string()
            }
        })
        .or_else(|| {
            key.name()
                .filter(|name| name.starts_with('F') && name[1..].parse::<u8>().is_ok())
                .map(|name| name.to_lowercase())
        })?;
    parts.push(key_name.as_str());
    Some(parts.join("-"))
}
