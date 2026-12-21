pub(super) mod window;

use adw::{gdk, gio, glib, gtk, prelude::*};
use gpui::{App, AsyncApp, Global};

use crate::{
    core::settings::{Settings, ThemeMode},
    platform::desktop::APP_ID,
};

#[derive(Clone)]
struct GtkApplication(adw::Application);

impl Global for GtkApplication {}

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
    app.connect_activate(move |_| async_app.update(super::show_history));
    set_appearance(cx);
    cx.observe_global::<Settings>(set_appearance).detach();
    cx.set_global(GtkApplication(app.clone()));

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
    cx.global::<GtkApplication>().0.clone()
}

pub(super) fn available(cx: &App) -> bool {
    cx.try_global::<GtkApplication>().is_some()
}

pub(super) fn application_icon(size: i32) -> gtk::Image {
    let icon = gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/clipo-icon-256.png"
    ))))
    .ok()
    .and_then(|icon| icon.scale_simple(size, size, gtk::gdk_pixbuf::InterpType::Bilinear));
    let icon = icon.map_or_else(
        || gtk::Image::from_icon_name(APP_ID),
        |icon| gtk::Image::from_paintable(Some(&gdk::Texture::for_pixbuf(&icon))),
    );
    icon.set_pixel_size(size);
    icon
}

pub(super) fn edit(app: &AsyncApp, edit: impl FnOnce(&mut Settings)) {
    app.update(|cx| edit(cx.global_mut::<Settings>()));
}
