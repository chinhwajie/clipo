use adw::{gdk, glib, gtk, prelude::*};
use gpui::App;

use crate::{
    core::settings::Settings,
    platform::desktop::{self, APP_ID},
    ui::{about, history, settings, shortcuts, window::WindowId},
};

use super::app;

pub(in crate::ui) fn show_history(cx: &mut App) {
    present(cx, WindowId::History, history::gtk::show);
}

pub(in crate::ui) fn show_settings(cx: &mut App) {
    close_history(cx);
    present(cx, WindowId::Settings, settings::gtk::show);
}

pub(in crate::ui) fn show_about(cx: &mut App) {
    close_history(cx);
    present(cx, WindowId::About, about::gtk::show);
}

fn present(cx: &mut App, id: WindowId, create: fn(&mut App)) {
    if let Some(window) = find(cx, id) {
        window.present();
    } else {
        create(cx);
    }
}

fn close_history(cx: &App) {
    if let Some(window) = find(cx, WindowId::History) {
        window.close();
    }
}

pub(in crate::ui) fn find(cx: &App, id: WindowId) -> Option<gtk::Window> {
    app(cx)
        .windows()
        .into_iter()
        .find(|window| window.widget_name() == id.name())
}

pub(in crate::ui) fn create(
    cx: &App,
    id: WindowId,
    width: i32,
    height: i32,
) -> adw::ApplicationWindow {
    let application = app(cx);
    let window = adw::ApplicationWindow::builder()
        .application(&application)
        .title(id.title())
        .icon_name(APP_ID)
        .default_width(width)
        .default_height(height)
        .build();
    window.set_widget_name(id.name());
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
            (true, gdk::Key::comma) => cx.update(crate::ui::show_settings),
            _ => {
                if let Some(binding) = shortcuts::gtk::binding(key, modifiers) {
                    let local = cx.update(|cx| {
                        !desktop::has_global_shortcut(cx)
                            && cx.global::<Settings>().history_shortcut.as_deref() == Some(&binding)
                    });
                    if local {
                        cx.update(crate::ui::show_history);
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

pub(in crate::ui) fn toolbar(
    window: &adw::ApplicationWindow,
    header: &adw::HeaderBar,
    content: &impl IsA<gtk::Widget>,
) {
    let root = adw::ToolbarView::new();
    root.add_top_bar(header);
    root.set_content(Some(content));
    window.set_content(Some(&root));
}

fn window_opened(window: &gtk::Window, cx: &App) {
    desktop::gtk_taskbar_icon::window_opened(window, cx);
}
