use gpui::{Bounds, Pixels, Point, Window, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        xproto::{AtomEnum, ConfigureWindowAux, ConnectionExt as _, Window as XWindow},
    },
    rust_connection::RustConnection,
};

use super::beside_pointer;

pub(super) struct Probe {
    connection: RustConnection,
    location: Point<Pixels>,
    area: Bounds<Pixels>,
}

pub(super) fn pointer() -> Option<Point<Pixels>> {
    None
}

pub(super) fn probe() -> Option<Probe> {
    let (connection, screen) = x11rb::connect(None).ok()?;
    let screen = connection.setup().roots.get(screen)?;
    let root = screen.root;
    let pointer = connection.query_pointer(root).ok()?.reply().ok()?;
    if !pointer.same_screen {
        return None;
    }
    let location = point(px(f32::from(pointer.root_x)), px(f32::from(pointer.root_y)));

    let root_bounds = Bounds::new(
        point(px(0.), px(0.)),
        size(
            px(f32::from(screen.width_in_pixels)),
            px(f32::from(screen.height_in_pixels)),
        ),
    );
    let monitor = connection
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .and_then(|info| {
            info.monitors.into_iter().find_map(|monitor| {
                let bounds = Bounds::new(
                    point(px(f32::from(monitor.x)), px(f32::from(monitor.y))),
                    size(px(f32::from(monitor.width)), px(f32::from(monitor.height))),
                );
                bounds.contains(&location).then_some(bounds)
            })
        })
        .unwrap_or(root_bounds);
    let area = work_area(&connection, root)
        .map(|work| monitor.intersect(&work))
        .filter(|work| !work.is_empty())
        .unwrap_or(monitor);

    Some(Probe {
        connection,
        location,
        area,
    })
}

fn work_area(connection: &RustConnection, root: XWindow) -> Option<Bounds<Pixels>> {
    let desktop_property = connection
        .intern_atom(true, b"_NET_CURRENT_DESKTOP")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let work_property = connection
        .intern_atom(true, b"_NET_WORKAREA")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let desktop = connection
        .get_property(false, root, desktop_property, AtomEnum::CARDINAL, 0, 1)
        .ok()?
        .reply()
        .ok()?
        .value32()?
        .next()?;
    let response = connection
        .get_property(
            false,
            root,
            work_property,
            AtomEnum::CARDINAL,
            desktop.checked_mul(4)?,
            4,
        )
        .ok()?
        .reply()
        .ok()?;
    let mut values = response.value32()?;
    Some(Bounds::new(
        point(
            px(values.next()? as i32 as f32),
            px(values.next()? as i32 as f32),
        ),
        size(px(values.next()? as f32), px(values.next()? as f32)),
    ))
}

pub(super) fn apply(window: &mut Window, _: Option<Point<Pixels>>, probe: Option<&Probe>) {
    let (Some(probe), Ok(handle)) = (probe, HasWindowHandle::window_handle(window)) else {
        return;
    };
    let xid = match handle.as_raw() {
        RawWindowHandle::Xlib(handle) => handle.window as XWindow,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        // Wayland lets the compositor decide where top-level windows are placed.
        _ => return,
    };

    let logical = window.bounds().size;
    let scale = window.scale_factor();
    let popup = size(logical.width * scale, logical.height * scale);
    let chosen = beside_pointer(probe.location, probe.area, popup);
    let changes = ConfigureWindowAux::new()
        .x(chosen.left().as_f32().round() as i32)
        .y(chosen.top().as_f32().round() as i32)
        .width(chosen.size.width.as_f32().round() as u32)
        .height(chosen.size.height.as_f32().round() as u32);
    let _ = probe.connection.configure_window(xid, &changes);
    let _ = probe.connection.flush();
}
