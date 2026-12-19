use gpui::{Bounds, Pixels, Point, Size, Window, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint,
    },
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GUITHREADINFO, GetCursorPos, GetGUIThreadInfo, GetWindowThreadProcessId,
            SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        },
    },
};

use super::{beside_caret, beside_pointer};

pub(super) type Probe = Bounds<Pixels>;

pub(super) fn pointer() -> Option<Point<Pixels>> {
    let mut cursor = POINT::default();
    // The destination is a live POINT and Windows fills it in screen coordinates.
    unsafe { GetCursorPos(&mut cursor) }.ok()?;
    Some(point(px(cursor.x as f32), px(cursor.y as f32)))
}

pub(super) fn probe() -> Option<Probe> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let mut process = 0;
    // A thread ID of zero asks Windows for the current foreground thread.
    unsafe {
        GetGUIThreadInfo(0, &mut info).ok()?;
        if info.hwndCaret.is_invalid()
            || GetWindowThreadProcessId(info.hwndCaret, Some(&mut process)) == 0
            || process == std::process::id()
        {
            return None;
        }
        let mut start = POINT {
            x: info.rcCaret.left,
            y: info.rcCaret.top,
        };
        let mut end = POINT {
            x: info.rcCaret.right,
            y: info.rcCaret.bottom,
        };
        if !ClientToScreen(info.hwndCaret, &mut start).as_bool()
            || !ClientToScreen(info.hwndCaret, &mut end).as_bool()
        {
            return None;
        }
        Some(rect_bounds(RECT {
            left: start.x,
            top: start.y,
            right: end.x,
            bottom: end.y,
        }))
    }
}

fn rect_bounds(rect: RECT) -> Bounds<Pixels> {
    Bounds::new(
        point(px(rect.left as f32), px(rect.top as f32)),
        size(
            px((rect.right - rect.left) as f32),
            px((rect.bottom - rect.top) as f32),
        ),
    )
}

fn monitor_area(
    anchor: Point<Pixels>,
    logical: Size<Pixels>,
    fallback_scale: f32,
) -> Option<(Bounds<Pixels>, Size<Pixels>)> {
    let pixel = POINT {
        x: anchor.x.as_f32() as i32,
        y: anchor.y.as_f32() as i32,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // Monitor information and DPI are queried in the desktop's Win32 coordinate space.
    let scale = unsafe {
        let monitor = MonitorFromPoint(pixel, MONITOR_DEFAULTTONULL);
        if monitor.is_invalid() || !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let (mut x, mut y) = (0, 0);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y)
            .ok()
            .filter(|_| x != 0)
            .map_or(fallback_scale, |_| x as f32 / 96.)
    };
    Some((
        rect_bounds(info.rcWork),
        size(logical.width * scale, logical.height * scale),
    ))
}

pub(super) fn apply(window: &mut Window, pointer: Option<Point<Pixels>>, caret: Option<&Probe>) {
    let logical = window.bounds().size;
    let scale = window.scale_factor();
    let chosen = caret
        .and_then(|caret| {
            let (area, popup) = monitor_area(caret.origin, logical, scale)?;
            beside_caret(*caret, area, popup)
        })
        .or_else(|| {
            let pointer = pointer?;
            let (area, popup) = monitor_area(pointer, logical, scale)?;
            Some(beside_pointer(pointer, area, popup))
        });
    let (Some(chosen), Ok(handle)) = (chosen, HasWindowHandle::window_handle(window)) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    // The Win32 handle is borrowed from the live GPUI window.
    unsafe {
        let _ = SetWindowPos(
            HWND(handle.hwnd.get() as *mut _),
            None,
            chosen.left().as_f32().round() as i32,
            chosen.top().as_f32().round() as i32,
            chosen.size.width.as_f32().round() as i32,
            chosen.size.height.as_f32().round() as i32,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
