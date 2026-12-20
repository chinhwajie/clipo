use std::sync::{Arc, LazyLock};

use gpui::{App, Task, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask, Window as XWindow},
};

use crate::platform::clipboard::{gnome_desktop, set_gnome_dock_icon_hidden};

use super::{
    Desktop,
    taskbar_icon::{Backend, Change, Control, app_windows},
};

pub(crate) const APP_ID: &str = "app.clipo";
pub(super) type DockRequest = (bool, Option<async_channel::Sender<Change>>);

pub(crate) fn window_icon() -> Option<Arc<image::RgbaImage>> {
    static ICON: LazyLock<Option<Arc<image::RgbaImage>>> = LazyLock::new(|| {
        image::load_from_memory_with_format(
            include_bytes!("../../../assets/clipo-icon-linux.png"),
            image::ImageFormat::Png,
        )
        .ok()
        .map(|icon| Arc::new(icon.into_rgba8()))
    });
    ICON.clone()
}

pub(super) async fn run_dock_requests(
    requests: async_channel::Receiver<DockRequest>,
    executor: gpui::BackgroundExecutor,
) {
    while let Ok((hidden, response)) = requests.recv().await {
        let result = executor
            .spawn(async move { set_gnome_dock_icon_hidden(hidden) })
            .await;
        if let Some(response) = response {
            let _ = response.try_send(result);
        }
    }
}

pub(super) struct TaskbarIcon;

impl Backend for TaskbarIcon {
    fn control(window: &Window) -> Option<Control> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Wayland(_) => icon_control(false),
            RawWindowHandle::Xcb(_) | RawWindowHandle::Xlib(_) => icon_control(true),
            _ => None,
        }
    }

    fn apply(hidden: bool, window: &Window, cx: &mut App) -> Task<Change> {
        if x11_window(window).is_some() {
            let windows = app_windows(window, cx, x11_window);
            let result = set_x11_dock_icon_hidden(&windows, hidden)
                .map_err(|_| "Could not update the taskbar icon.");
            return Task::ready(result);
        }

        apply_gnome(hidden, cx)
    }

    fn window_opened(hidden: bool, window: &Window, cx: &App) {
        if let Some(xid) = x11_window(window) {
            if hidden {
                let _ = set_x11_dock_icon_hidden(&[xid], true);
            }
        } else if Self::control(window).is_some() {
            synchronize_gnome(hidden, cx);
        }
    }
}

pub(super) fn icon_control(x11: bool) -> Option<Control> {
    if x11 {
        Some(Control {
            label: "Hide taskbar icon",
            help: "Keep Clipo in the tray and out of the taskbar.",
        })
    } else if gnome_desktop() {
        Some(Control {
            label: "Hide Dock icon",
            help: "Keep Clipo in the tray. Requires the Clipo Clipboard Bridge on GNOME 50 or newer.",
        })
    } else {
        None
    }
}

pub(super) fn apply_gnome(hidden: bool, cx: &App) -> Task<Change> {
    let (sender, receiver) = async_channel::bounded(1);
    let _ = cx
        .global::<Desktop>()
        .dock_requests
        .try_send((hidden, Some(sender)));
    cx.background_executor().spawn(async move {
        receiver
            .recv()
            .await
            .unwrap_or(Err("Could not update the Dock icon."))
    })
}

pub(super) fn synchronize_gnome(hidden: bool, cx: &App) {
    let _ = cx
        .global::<Desktop>()
        .dock_requests
        .try_send((hidden, None));
}

fn x11_window(window: &Window) -> Option<XWindow> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        _ => None,
    }
}

pub(super) fn set_x11_dock_icon_hidden(windows: &[XWindow], hidden: bool) -> anyhow::Result<()> {
    let (connection, _) = x11rb::connect(None)?;
    let state = connection
        .intern_atom(false, b"_NET_WM_STATE")?
        .reply()?
        .atom;
    let skip = connection
        .intern_atom(false, b"_NET_WM_STATE_SKIP_TASKBAR")?
        .reply()?
        .atom;
    for &window in windows {
        let root = connection.get_geometry(window)?.reply()?.root;
        let event = ClientMessageEvent::new(32, window, state, [u32::from(hidden), skip, 0, 1, 0]);
        connection.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        )?;
    }
    connection.flush()?;
    Ok(())
}
