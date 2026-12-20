use adw::{gtk, prelude::*};
use gdk4_x11::{X11Display, X11Surface};
use gpui::{App, Task};

use super::{
    linux,
    taskbar_icon::{self, Backend, Change, Control},
};

struct GtkTaskbarIcon;

impl Backend<gtk::Window> for GtkTaskbarIcon {
    fn control(window: &gtk::Window) -> Option<Control> {
        linux::icon_control(WidgetExt::display(window).is::<X11Display>())
    }

    fn apply(hidden: bool, window: &gtk::Window, cx: &mut App) -> Task<Change> {
        if WidgetExt::display(window).is::<X11Display>() {
            let windows = window
                .application()
                .into_iter()
                .flat_map(|app| app.windows())
                .filter_map(|window| xid(&window))
                .collect::<Vec<_>>();
            Task::ready(
                linux::set_x11_dock_icon_hidden(&windows, hidden)
                    .map_err(|_| "Could not update the taskbar icon."),
            )
        } else {
            linux::apply_gnome(hidden, cx)
        }
    }

    fn window_opened(hidden: bool, window: &gtk::Window, cx: &App) {
        if let Some(xid) = xid(window) {
            if hidden {
                let _ = linux::set_x11_dock_icon_hidden(&[xid], true);
            }
        } else if Self::control(window).is_some() {
            linux::synchronize_gnome(hidden, cx);
        }
    }
}

pub(crate) fn control(window: &gtk::Window) -> Option<Control> {
    GtkTaskbarIcon::control(window)
}

pub(crate) fn toggle(window: &gtk::Window, cx: &mut App) {
    taskbar_icon::change(cx, |hidden, cx| GtkTaskbarIcon::apply(hidden, window, cx));
}

pub(crate) fn window_opened(window: &gtk::Window, cx: &App) {
    GtkTaskbarIcon::window_opened(taskbar_icon::effective(cx), window, cx);
}

fn xid(window: &gtk::Window) -> Option<u32> {
    let surface = window.surface()?.downcast::<X11Surface>().ok()?;
    u32::try_from(surface.xid()).ok()
}
