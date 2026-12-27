use std::{
    cell::RefCell,
    collections::HashMap,
    fs::{File, TryLockError},
    io,
    path::Path,
};

use ::windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, GetLastError, HWND, LPARAM, SetLastError, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            WindowsAndMessaging::{
                DestroyIcon, GWL_EXSTYLE, GetWindowLongPtrW, HICON, ICON_BIG, ICON_SMALL,
                IMAGE_ICON, IsIconic, IsWindowVisible, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON,
                SM_CXSMICON, SM_CYICON, SM_CYSMICON, SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNA,
                SendMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, WM_SETICON,
                WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
            },
        },
    },
    core::PCWSTR,
};
use gpui::{App, Task, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::taskbar_icon::{Backend, Change, Control, app_windows};

pub(crate) fn lock_instance(data_directory: &Path) -> io::Result<Option<File>> {
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(data_directory.join("instance.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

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

pub(super) fn apply_window_icon(window: &Window) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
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

pub(super) struct TaskbarIcon;

impl Backend for TaskbarIcon {
    fn control(window: &Window) -> Option<Control> {
        hwnd(window).map(|_| Control {
            label: "Hide taskbar icon",
            help: "Keep Clipo available in the notification area.",
        })
    }

    fn apply(hidden: bool, window: &Window, cx: &mut App) -> Task<Change> {
        let was_active = window.is_window_active();
        let windows = app_windows(window, cx, hwnd);
        let result = update_taskbar(&windows, hidden);
        if was_active {
            window.activate_window();
        }
        Task::ready(result)
    }

    fn window_opened(hidden: bool, window: &Window, _: &App) {
        if hidden && let Some(hwnd) = hwnd(window) {
            let _ = update_taskbar(&[hwnd], true);
        }
    }
}

fn hwnd(window: &Window) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    Some(HWND(handle.hwnd.get() as *mut _))
}

pub(super) fn activate_history_window(window: &Window, cx: &App) {
    let window = window.window_handle();
    let mut app = cx.to_async();
    cx.foreground_executor()
        .spawn(async move {
            let Ok(Some(hwnd)) = window.update(&mut app, |_, window, _| hwnd(window)) else {
                return;
            };
            // Activate outside the app update because Win32 can dispatch input
            // synchronously back into GPUI.
            let _ = unsafe { SetForegroundWindow(hwnd) };
        })
        .detach();
}

fn update_taskbar(windows: &[HWND], hidden: bool) -> Change {
    const FAILED: &str = "Could not update the taskbar icon.";
    let mut changed = Vec::new();
    let (add, remove) = if hidden {
        (WS_EX_TOOLWINDOW, WS_EX_APPWINDOW)
    } else {
        (WS_EX_APPWINDOW, WS_EX_TOOLWINDOW)
    };
    for &hwnd in windows {
        // The calling UI thread owns all of these live, top-level windows.
        let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
        let desired = (current | add.0 as isize) & !(remove.0 as isize);
        if current == desired {
            continue;
        }
        if !set_window_style(hwnd, desired) {
            for (window, style) in changed {
                set_window_style(window, style);
            }
            return Err(FAILED);
        }
        changed.push((hwnd, current));
    }
    Ok(())
}

fn set_window_style(hwnd: HWND, style: isize) -> bool {
    // Win32 recalculates taskbar eligibility on the next show. Preserve
    // visibility and minimization, and let the caller restore focus.
    unsafe {
        let visible = IsWindowVisible(hwnd).as_bool();
        let show = if IsIconic(hwnd).as_bool() {
            SW_SHOWMINNOACTIVE
        } else {
            SW_SHOWNA
        };
        if visible {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        SetLastError(ERROR_SUCCESS);
        let previous = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
        let applied = previous != 0 || GetLastError() == ERROR_SUCCESS;
        if visible {
            let _ = ShowWindow(hwnd, show);
        }
        applied
    }
}

#[cfg(test)]
mod tests {
    use super::lock_instance;

    #[test]
    fn a_second_instance_can_start_only_after_the_first_releases_the_lock() {
        let directory = tempfile::tempdir().unwrap();
        let first = lock_instance(directory.path()).unwrap().unwrap();
        assert!(lock_instance(directory.path()).unwrap().is_none());
        drop(first);
        assert!(lock_instance(directory.path()).unwrap().is_some());
    }
}
