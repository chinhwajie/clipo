use std::{cell::RefCell, collections::HashMap};

use ::windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            WindowsAndMessaging::{
                DestroyIcon, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW,
                SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
            },
        },
    },
    core::PCWSTR,
};
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

// Integer resource identifier as passed by the Win32 MAKEINTRESOURCE macro.
const APP_ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        // This icon was loaded without LR_SHARED and belongs to the cache.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

thread_local! {
    // WM_SETICON borrows each handle for the lifetime of the window. GPUI's
    // windows share this UI-thread cache and are destroyed before it drops.
    static ICONS: RefCell<HashMap<(i32, i32), Icon>> = RefCell::default();
}

pub(crate) fn apply_window_icon(window: &Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut _);
    // The HWND belongs to this window and resource 1 is linked into the executable.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd);
        for (kind, x, y) in [
            (ICON_SMALL, SM_CXSMICON, SM_CYSMICON),
            (ICON_BIG, SM_CXICON, SM_CYICON),
        ] {
            let width = GetSystemMetricsForDpi(x, dpi);
            let height = GetSystemMetricsForDpi(y, dpi);
            let icon = ICONS.with(|cache| {
                let mut cache = cache.borrow_mut();
                if let Some(icon) = cache.get(&(width, height)) {
                    return Some(icon.0);
                }
                let image = LoadImageW(
                    Some(module.into()),
                    APP_ICON,
                    IMAGE_ICON,
                    width,
                    height,
                    LR_DEFAULTCOLOR,
                )
                .ok()?;
                let icon = HICON(image.0);
                cache.insert((width, height), Icon(icon));
                Some(icon)
            });
            if let Some(icon) = icon {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
            }
        }
    }
}
