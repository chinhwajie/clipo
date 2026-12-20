mod history;
mod settings;

use adw::{gdk, gio, glib, gtk, prelude::*};
use gpui::{App, AsyncApp, Global};

use crate::{
    core::{
        history::HistoryService,
        settings::{Settings, ThemeMode},
    },
    platform::desktop::{self, APP_ID},
};

use super::{
    shortcuts,
    updates::{self, UpdateStatus},
};

#[derive(Clone)]
struct Desktop(adw::Application);

impl Global for Desktop {}

pub(super) fn initialize(cx: &mut App) -> anyhow::Result<()> {
    adw::init()?;
    if let Some(display) = gdk::Display::default() {
        let styles = gtk::CssProvider::new();
        styles.load_from_data(include_str!("compact.css"));
        gtk::style_context_add_provider_for_display(
            &display,
            &styles,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(None::<&gio::Cancellable>)?;
    let async_app = cx.to_async();
    app.connect_activate(move |_| async_app.update(show_history));
    set_appearance(cx);
    cx.observe_global::<Settings>(set_appearance).detach();
    cx.set_global(Desktop(app.clone()));

    // GPUI still hosts the shared services and their tasks. Pump GTK on the
    // same thread, outside an active GPUI app borrow, for native callbacks.
    cx.spawn(async move |cx| {
        let context = glib::MainContext::default();
        loop {
            for _ in 0..32 {
                if !context.iteration(false) {
                    break;
                }
            }
            let interval = if app.windows().is_empty() { 100 } else { 8 };
            cx.background_executor()
                .timer(std::time::Duration::from_millis(interval))
                .await;
        }
    })
    .detach();
    Ok(())
}

fn set_appearance(cx: &mut App) {
    adw::StyleManager::default().set_color_scheme(match cx.global::<Settings>().theme {
        ThemeMode::FollowSystem => adw::ColorScheme::Default,
        ThemeMode::Light => adw::ColorScheme::ForceLight,
        ThemeMode::Dark => adw::ColorScheme::ForceDark,
    });
}

fn app(cx: &App) -> adw::Application {
    cx.global::<Desktop>().0.clone()
}

pub(super) fn available(cx: &App) -> bool {
    cx.try_global::<Desktop>().is_some()
}

pub(super) fn show_history(cx: &mut App) {
    cx.global::<HistoryService>().check_now();
    if let Some(window) = find(cx, "history") {
        window.present();
    } else {
        history::show(cx);
    }
}

pub(super) fn show_settings(cx: &mut App) {
    close_history(cx);
    if let Some(window) = find(cx, "settings") {
        window.present();
    } else {
        settings::show(cx);
    }
}

pub(super) fn show_about(cx: &mut App) {
    close_history(cx);
    if let Some(window) = find(cx, "about") {
        window.present();
        return;
    }
    let window = window(cx, "about", "About Clipo", 362, 208);
    window.set_resizable(false);
    let body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    body.set_margin_top(12);
    body.set_margin_bottom(12);
    body.set_margin_start(12);
    body.set_margin_end(12);
    body.set_valign(gtk::Align::Center);

    let identity = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    identity.set_halign(gtk::Align::Center);
    identity.append(&application_icon(48));
    let labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    labels.set_valign(gtk::Align::Center);
    let title = gtk::Label::builder().label("Clipo").xalign(0.).build();
    title.add_css_class("title-3");
    labels.append(&title);
    let version = gtk::Label::builder()
        .label(concat!("Version ", env!("CARGO_PKG_VERSION")))
        .xalign(0.)
        .build();
    version.add_css_class("dim-label");
    labels.append(&version);
    identity.append(&labels);
    body.append(&identity);
    let releases = gtk::LinkButton::with_label(
        "https://github.com/chinhwajie/clipo/releases",
        "GitHub Releases",
    );
    body.append(&update_controls(cx, Some(&releases)));
    toolbar(&window, &adw::HeaderBar::new(), &body);
    window.present();
}

fn application_icon(size: i32) -> gtk::Image {
    let icon = gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(include_bytes!(
        "../../../assets/clipo-icon-256.png"
    )))
    .ok()
    .and_then(|icon| icon.scale_simple(size, size, gtk::gdk_pixbuf::InterpType::Bilinear));
    let icon = icon.map_or_else(
        || gtk::Image::from_icon_name(APP_ID),
        |icon| gtk::Image::from_paintable(Some(&gdk::Texture::for_pixbuf(&icon))),
    );
    icon.set_pixel_size(size);
    icon
}

pub(super) fn save_history_geometry(cx: &mut App) {
    let Some(window) = find(cx, "history") else {
        return;
    };
    let pane = window
        .clone()
        .downcast::<adw::ApplicationWindow>()
        .ok()
        .and_then(|window| window.content()?.downcast::<adw::ToolbarView>().ok())
        .and_then(|toolbar| toolbar.content()?.downcast::<gtk::Paned>().ok());
    if let Some(geometry) = pane.and_then(|pane| history::Geometry::from_window(&window, &pane)) {
        geometry.save(cx.global_mut::<Settings>());
    }
}

fn close_history(cx: &App) {
    if let Some(window) = find(cx, "history") {
        window.close();
    }
}

fn find(cx: &App, name: &str) -> Option<gtk::Window> {
    app(cx)
        .windows()
        .into_iter()
        .find(|window| window.widget_name() == name)
}

fn window(cx: &App, name: &str, title: &str, width: i32, height: i32) -> adw::ApplicationWindow {
    let application = app(cx);
    let window = adw::ApplicationWindow::builder()
        .application(&application)
        .title(title)
        .icon_name(APP_ID)
        .default_width(width)
        .default_height(height)
        .build();
    window.set_widget_name(name);
    let commands = gtk::EventControllerKey::new();
    let cx = cx.to_async();
    let app = cx.clone();
    let window_ref = window.downgrade();
    commands.connect_key_pressed(move |_, key, _, modifiers| {
        let control = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
        match (control, key) {
            (_, gdk::Key::Escape) | (true, gdk::Key::w) => {
                if let Some(window) = window_ref.upgrade() {
                    window.close();
                }
            }
            (true, gdk::Key::q) => cx.update(|cx| cx.quit()),
            (true, gdk::Key::comma) => cx.update(show_settings),
            _ => {
                if let Some(binding) = settings::shortcut(key, modifiers) {
                    let local = cx.update(|cx| {
                        !desktop::has_global_shortcut(cx)
                            && cx.global::<Settings>().history_shortcut.as_deref() == Some(&binding)
                    });
                    if local {
                        cx.update(show_history);
                        return glib::Propagation::Stop;
                    }
                }
                return glib::Propagation::Proceed;
            }
        }
        glib::Propagation::Stop
    });
    window.add_controller(commands);
    window.connect_map(move |window| {
        // The X11 surface exists after mapping. Run after the map callback so
        // programmatic presentation can return any active GPUI borrow first.
        let app = app.clone();
        let window = window.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(window) = window.upgrade() {
                app.update(|cx| window_opened(window.upcast_ref(), cx));
            }
        });
    });
    window
}

fn toolbar(
    window: &adw::ApplicationWindow,
    header: &adw::HeaderBar,
    content: &impl IsA<gtk::Widget>,
) {
    let root = adw::ToolbarView::new();
    root.add_top_bar(header);
    root.set_content(Some(content));
    window.set_content(Some(&root));
}

fn update_controls(cx: &mut App, link: Option<&gtk::LinkButton>) -> gtk::Box {
    let controls = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let status = gtk::Label::new(None);
    status.set_wrap(true);
    controls.append(&status);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::Center);
    let check = gtk::Button::with_label("Check for Updates");
    let action = gtk::Button::new();
    action.add_css_class("suggested-action");
    buttons.append(&check);
    buttons.append(&action);
    if let Some(link) = link {
        buttons.append(link);
    }
    controls.append(&buttons);

    let app = cx.to_async();
    check.connect_clicked(move |_| app.update(updates::check));
    let app = cx.to_async();
    action.connect_clicked(move |_| {
        app.update(|cx| {
            if let Some((_, apply)) = cx.global::<UpdateStatus>().action() {
                apply(cx);
            }
        })
    });
    let update = |status: &gtk::Label,
                  check: &gtk::Button,
                  action: &gtk::Button,
                  link: Option<&gtk::LinkButton>,
                  cx: &App| {
        let state = cx.global::<UpdateStatus>();
        status.set_label(&state.description());
        check.set_sensitive(state.can_check());
        let label = state.action().map(|(label, _)| label);
        action.set_visible(label.is_some());
        action.set_label(label.unwrap_or_default());
        if let Some(link) = link {
            let compact = label.is_some();
            check.set_label(if compact {
                "Check"
            } else {
                "Check for Updates"
            });
            link.set_label(if compact {
                "Releases"
            } else {
                "GitHub Releases"
            });
        }
    };
    update(&status, &check, &action, link, cx);
    let refs = (status.downgrade(), check.downgrade(), action.downgrade());
    let link = link.map(gtk::LinkButton::downgrade);
    let subscription = cx.observe_global::<UpdateStatus>(move |cx| {
        if let (Some(status), Some(check), Some(action)) =
            (refs.0.upgrade(), refs.1.upgrade(), refs.2.upgrade())
        {
            let link = link.as_ref().and_then(glib::WeakRef::upgrade);
            update(&status, &check, &action, link.as_ref(), cx);
        }
    });
    controls.connect_destroy(move |_| {
        let _ = &subscription;
    });
    controls
}

fn window_opened(window: &gtk::Window, cx: &App) {
    desktop::gtk_taskbar_icon::window_opened(window, cx);
}

fn edit(app: &AsyncApp, edit: impl FnOnce(&mut Settings)) {
    app.update(|cx| edit(cx.global_mut::<Settings>()));
}
