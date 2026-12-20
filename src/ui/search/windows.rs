use std::cell::Cell;

use async_channel::Sender;
use gpui::{Action, Bounds, Pixels, Window, WindowAppearance};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{
            CreateSolidBrush, DEFAULT_GUI_FONT, DeleteObject, GetStockObject, HBRUSH, HDC,
            InvalidateRect, SetBkColor, SetTextColor,
        },
        UI::{
            Controls::{EM_SETCUEBANNER, EM_SETMARGINS},
            Input::KeyboardAndMouse::{
                GetActiveWindow, GetKeyState, SetFocus, VIRTUAL_KEY, VK_CONTROL, VK_DOWN,
                VK_ESCAPE, VK_F, VK_LEFT, VK_MENU, VK_OEM_COMMA, VK_Q, VK_RETURN, VK_RIGHT,
                VK_SHIFT, VK_UP, VK_W,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, EC_LEFTMARGIN, EC_RIGHTMARGIN, EN_CHANGE,
                ES_AUTOHSCROLL, GetWindowTextLengthW, GetWindowTextW, SWP_NOACTIVATE, SWP_NOZORDER,
                SendMessageW, SetWindowPos, SetWindowTextW, WINDOW_EX_STYLE, WM_CHAR, WM_COMMAND,
                WM_CTLCOLOREDIT, WM_IME_ENDCOMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN,
                WM_NCDESTROY, WM_SETFONT, WS_BORDER, WS_CHILD, WS_VISIBLE,
            },
        },
    },
    core::w,
};

use crate::ui::shortcuts::{CloseWindow, FocusSearch, OpenSettings, Quit};

use super::{SearchCommand, native::ControlEvent};

pub(super) struct Control {
    parent: HWND,
    state: Box<EditState>,
}

struct EditState {
    edit: Cell<HWND>,
    events: Sender<ControlEvent>,
    composing: Cell<bool>,
    dark_brush: HBRUSH,
    dark: Cell<bool>,
}

impl EditState {
    fn publish(&self) {
        let edit = self.edit.get();
        // SAFETY: called on the owning UI thread while the edit control is live.
        let query = unsafe {
            let mut text = vec![0; GetWindowTextLengthW(edit).max(0) as usize + 1];
            let length = GetWindowTextW(edit, &mut text).max(0) as usize;
            String::from_utf16_lossy(&text[..length])
        };
        let _ = self.events.try_send(ControlEvent::Commit(query));
    }
}

impl Control {
    pub(super) fn attach(window: &Window, events: Sender<ControlEvent>) -> Option<Self> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return None;
        };
        let parent = HWND(handle.hwnd.get() as *mut _);
        // SAFETY: the handle is GPUI's current window on this UI thread.
        unsafe {
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_BORDER
                    | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                0,
                0,
                Some(parent),
                None,
                None,
                None,
            )
            .ok()?;
            let state = Box::new(EditState {
                edit: Cell::new(edit),
                events,
                composing: Cell::new(false),
                dark_brush: CreateSolidBrush(DARK_BACKGROUND),
                dark: Cell::new(false),
            });
            let control = Self { parent, state };
            let id = control.subclass_id();
            if !SetWindowSubclass(edit, Some(edit_proc), id, id).as_bool()
                || !SetWindowSubclass(parent, Some(parent_proc), id, id).as_bool()
            {
                return None;
            }
            SendMessageW(
                edit,
                WM_SETFONT,
                Some(WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize)),
                None,
            );
            SendMessageW(
                edit,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(w!("Search history…").as_ptr() as isize)),
            );
            Some(control)
        }
    }

    pub(super) fn place(
        &self,
        bounds: Bounds<Pixels>,
        window: &Window,
        appearance: WindowAppearance,
    ) {
        let edit = self.state.edit.get();
        let scale = window.scale_factor();
        let pixel = |points: Pixels| (points.as_f32() * scale).round() as i32;
        let margin = (6. * scale).round() as isize;
        let dark = matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        );
        // SAFETY: all edit messages and positioning run on the window's UI thread.
        unsafe {
            let _ = SetWindowPos(
                edit,
                None,
                pixel(bounds.left()),
                pixel(bounds.top()),
                pixel(bounds.right()) - pixel(bounds.left()),
                pixel(bounds.bottom()) - pixel(bounds.top()),
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            SendMessageW(
                edit,
                EM_SETMARGINS,
                Some(WPARAM((EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize)),
                Some(LPARAM(margin | (margin << 16))),
            );
            if self.state.dark.replace(dark) != dark {
                let _ = InvalidateRect(Some(edit), None, true);
            }
        }
    }

    pub(super) fn focus(&self) {
        // SAFETY: the EDIT child belongs to this thread, and the popup is already active.
        unsafe {
            if GetActiveWindow() == self.parent {
                let _ = SetFocus(Some(self.state.edit.get()));
            }
        }
    }

    pub(super) fn composing(&self) -> bool {
        self.state.composing.get()
    }

    pub(super) fn clear(&self) {
        // SAFETY: the control is on the calling UI thread and the string is static.
        let _ = unsafe { SetWindowTextW(self.state.edit.get(), w!("")) };
    }

    fn subclass_id(&self) -> usize {
        (&*self.state as *const EditState) as usize
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        // SAFETY: uninstall callbacks before releasing EditState. The child clears
        // its handle during WM_NCDESTROY if the parent was destroyed first.
        unsafe {
            let id = self.subclass_id();
            let _ = RemoveWindowSubclass(self.parent, Some(parent_proc), id);
            let edit = self.state.edit.get();
            if !edit.is_invalid() {
                let _ = RemoveWindowSubclass(edit, Some(edit_proc), id);
                let _ = DestroyWindow(edit);
            }
            if !self.state.dark_brush.is_invalid() {
                let _ = DeleteObject(self.state.dark_brush.into());
            }
        }
    }
}

const DARK_BACKGROUND: COLORREF = COLORREF(0x00242424);
const DARK_TEXT: COLORREF = COLORREF(0x00efefef);

unsafe extern "system" fn parent_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: both subclass callbacks are installed and removed on the owner thread.
    let state = unsafe { &*(data as *const EditState) };
    if lparam.0 as *mut std::ffi::c_void == state.edit.get().0 {
        if message == WM_COMMAND && (wparam.0 >> 16) as u32 == EN_CHANGE && !state.composing.get() {
            state.publish();
        }
        if message == WM_CTLCOLOREDIT && state.dark.get() && !state.dark_brush.is_invalid() {
            let dc = HDC(wparam.0 as *mut _);
            // SAFETY: WM_CTLCOLOREDIT supplies a borrowed DC for this paint call.
            unsafe {
                SetTextColor(dc, DARK_TEXT);
                SetBkColor(dc, DARK_BACKGROUND);
            }
            return LRESULT(state.dark_brush.0 as isize);
        }
    }
    // SAFETY: forward the original message to the installed Win32 subclass chain.
    unsafe {
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(parent_proc), id);
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

unsafe extern "system" fn edit_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: this callback runs while the owning Control's state is live.
    let state = unsafe { &*(data as *const EditState) };
    match message {
        WM_KEYDOWN if !state.composing.get() => {
            if let Some(action) = window_action(VIRTUAL_KEY(wparam.0 as u16)) {
                let _ = state.events.try_send(ControlEvent::Action(action));
                return LRESULT(0);
            }
            let command = match wparam.0 as u16 {
                key if key == VK_UP.0 => Some(SearchCommand::Previous),
                key if key == VK_DOWN.0 => Some(SearchCommand::Next),
                key if key == VK_RETURN.0 => Some(SearchCommand::Copy),
                key if key == VK_ESCAPE.0 => Some(SearchCommand::Cancel),
                key if matches!(VIRTUAL_KEY(key), VK_LEFT | VK_RIGHT) && preview_arrows(hwnd) => {
                    if key == VK_LEFT.0 {
                        Some(SearchCommand::HidePreview)
                    } else {
                        Some(SearchCommand::ShowPreview)
                    }
                }
                _ => None,
            };
            if let Some(command) = command {
                let _ = state.events.try_send(ControlEvent::Command(command));
                return LRESULT(0);
            }
        }
        // TranslateMessage posts a separate character for these consumed keys.
        WM_CHAR if !state.composing.get() && matches!(wparam.0, 6 | 13 | 17 | 23 | 27) => {
            return LRESULT(0);
        }
        WM_IME_STARTCOMPOSITION => state.composing.set(true),
        WM_IME_ENDCOMPOSITION => {
            // SAFETY: let the native EDIT finish updating its text before publishing.
            let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
            state.composing.set(false);
            state.publish();
            return result;
        }
        WM_NCDESTROY => {
            state.edit.set(HWND::default());
            // SAFETY: remove this callback before the EDIT handle becomes invalid.
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(edit_proc), id) };
        }
        _ => {}
    }
    // SAFETY: forward standard editing, mouse and IME messages to the native control.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn preview_arrows(hwnd: HWND) -> bool {
    // SAFETY: the EDIT handle and keyboard state belong to this UI thread.
    unsafe {
        GetWindowTextLengthW(hwnd) == 0
            && [VK_CONTROL, VK_MENU, VK_SHIFT]
                .into_iter()
                .all(|key| GetKeyState(i32::from(key.0)) >= 0)
    }
}

fn window_action(key: VIRTUAL_KEY) -> Option<Box<dyn Action>> {
    // SAFETY: GetKeyState reads modifier state for the current UI thread's message.
    let pressed = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key.0)) < 0 };
    if !pressed(VK_CONTROL) || pressed(VK_SHIFT) || pressed(VK_MENU) {
        return None;
    }
    match key {
        VK_F => Some(Box::new(FocusSearch)),
        VK_W => Some(Box::new(CloseWindow)),
        VK_Q => Some(Box::new(Quit)),
        VK_OEM_COMMA => Some(Box::new(OpenSettings)),
        _ => None,
    }
}
