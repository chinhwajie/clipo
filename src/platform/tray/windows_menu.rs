use std::cell::Cell;

use tray_icon::{
    TrayIcon,
    menu::{ContextMenu, Menu},
};
use windows::{
    UI::ViewManagement::{UIColorType, UISettings},
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            CreateFontIndirectW, CreateRoundRectRgn, CreateSolidBrush, DC_BRUSH, DEFAULT_GUI_FONT,
            DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, FillRect, FrameRect,
            GetDC, GetStockObject, GetTextExtentPoint32W, GetWindowDC, HBRUSH, HFONT, HGDIOBJ,
            MONITOR_DEFAULTTONEAREST, MonitorFromPoint, NULL_PEN, ReleaseDC, RestoreDC, RoundRect,
            SaveDC, SelectObject, SetBkMode, SetDCBrushColor, SetTextColor, SetWindowRgn,
            TRANSPARENT, WindowFromDC,
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            Controls::{
                DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_GRAYED, ODS_SELECTED, ODT_MENU,
            },
            HiDpi::{
                GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI, SystemParametersInfoForDpi,
            },
            Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                GetClassNameW, GetCursorPos, GetMenuItemCount, GetMenuItemInfoW, GetMenuStringW,
                GetWindowRect, HMENU, MENUINFO, MENUITEMINFOW, MF_BYCOMMAND, MFT_OWNERDRAW,
                MFT_SEPARATOR, MIIM_DATA, MIIM_FTYPE, MIM_BACKGROUND, NONCLIENTMETRICSW,
                SPI_GETHIGHCONTRAST, SPI_GETNONCLIENTMETRICS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
                SetMenuInfo, SetMenuItemInfoW, SystemParametersInfoW, WM_DRAWITEM,
                WM_INITMENUPOPUP, WM_MEASUREITEM, WM_NCDESTROY, WM_NCPAINT, WM_UNINITMENUPOPUP,
            },
        },
    },
    core::w,
};

const BACKGROUND: COLORREF = COLORREF(0x00232221);
const SELECTION: COLORREF = COLORREF(0x003a3836);
const BORDER: COLORREF = COLORREF(0x00403e3c);
const DIVIDER: COLORREF = COLORREF(0x003c3a38);
const TEXT: COLORREF = COLORREF(0x00f2f1f0);
const DISABLED_TEXT: COLORREF = COLORREF(0x009b9793);
const SUBCLASS_ID: usize = 1;
const DIVIDER_ITEM: usize = 1;

pub(super) struct MenuTheme {
    owner: HWND,
    state: Box<MenuState>,
}

struct MenuState {
    menu: HMENU,
    background: HBRUSH,
    dark: Cell<bool>,
    font: Cell<HFONT>,
    dpi: Cell<u32>,
    popup: Cell<HWND>,
}

impl MenuTheme {
    pub(super) fn attach(tray: &TrayIcon, menu: &Menu) -> Option<Self> {
        let owner = HWND(tray.window_handle());
        // The tray owns both handles on this UI thread and outlives the subclass.
        let background = unsafe { CreateSolidBrush(BACKGROUND) };
        if background.is_invalid() {
            return None;
        }
        let theme = Self {
            owner,
            state: Box::new(MenuState {
                menu: HMENU(menu.hpopupmenu() as *mut _),
                background,
                dark: Cell::new(false),
                font: Cell::new(HFONT::default()),
                dpi: Cell::new(96),
                popup: Cell::new(HWND::default()),
            }),
        };
        let state = &*theme.state as *const MenuState;
        unsafe { SetWindowSubclass(owner, Some(menu_proc), SUBCLASS_ID, state as usize) }
            .as_bool()
            .then_some(theme)
    }
}

impl Drop for MenuTheme {
    fn drop(&mut self) {
        // Detach callbacks and release the menu's brush before dropping the tray.
        unsafe {
            let _ = RemoveWindowSubclass(self.owner, Some(menu_proc), SUBCLASS_ID);
            self.state.clear_popup_frame();
            self.state.set_dark(false);
            let _ = DeleteObject(self.state.background.into());
            let font = self.state.font.get();
            if !font.is_invalid() {
                let _ = DeleteObject(font.into());
            }
        }
    }
}

impl MenuState {
    unsafe fn clear_popup_frame(&self) {
        let popup = self.popup.replace(HWND::default());
        if !popup.is_invalid()
            && unsafe { RemoveWindowSubclass(popup, Some(popup_frame_proc), SUBCLASS_ID) }.as_bool()
        {
            let _ = unsafe { SetWindowRgn(popup, None, false) };
        }
    }

    unsafe fn set_dark(&self, dark: bool) {
        if self.dark.replace(dark) == dark {
            return;
        }
        let background = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND,
            hbrBack: if dark {
                self.background
            } else {
                HBRUSH::default()
            },
            ..Default::default()
        };
        unsafe {
            let _ = SetMenuInfo(self.menu, &background);
            for index in 0..GetMenuItemCount(Some(self.menu)).max(0) as u32 {
                let mut item = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_DATA,
                    ..Default::default()
                };
                if GetMenuItemInfoW(self.menu, index, true, &mut item).is_err() {
                    continue;
                }
                if dark {
                    if item.fType.contains(MFT_SEPARATOR) {
                        item.dwItemData = DIVIDER_ITEM;
                    }
                    item.fType |= MFT_OWNERDRAW;
                } else {
                    item.fType &= !MFT_OWNERDRAW;
                    if item.dwItemData == DIVIDER_ITEM {
                        item.dwItemData = 0;
                    }
                }
                let _ = SetMenuItemInfoW(self.menu, index, true, &item);
            }
        }
    }

    fn scaled(&self, pixels: i32) -> i32 {
        (pixels * self.dpi.get() as i32 + 48) / 96
    }

    unsafe fn refresh_font(&self, owner: HWND) {
        let mut point = POINT::default();
        let mut dpi = unsafe { GetDpiForWindow(owner) }.max(96);
        let mut dpi_y = 0;
        unsafe {
            if GetCursorPos(&mut point).is_ok() {
                let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
                let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            }
            self.dpi.set(dpi.max(96));
            let mut metrics = NONCLIENTMETRICSW {
                cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
                ..Default::default()
            };
            let font = SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS.0,
                metrics.cbSize,
                Some((&mut metrics as *mut NONCLIENTMETRICSW).cast()),
                0,
                self.dpi.get(),
            )
            .map_or_else(
                |_| HFONT::default(),
                |_| CreateFontIndirectW(&metrics.lfMenuFont),
            );
            let old = self.font.replace(font);
            if !old.is_invalid() {
                let _ = DeleteObject(old.into());
            }
        }
    }

    unsafe fn font(&self) -> HGDIOBJ {
        let font = self.font.get();
        if font.is_invalid() {
            unsafe { GetStockObject(DEFAULT_GUI_FONT) }
        } else {
            font.into()
        }
    }

    unsafe fn text(&self, id: u32) -> Vec<u16> {
        unsafe {
            let length = GetMenuStringW(self.menu, id, None, MF_BYCOMMAND).max(0) as usize;
            let mut buffer = vec![0; length + 1];
            let length = GetMenuStringW(self.menu, id, Some(&mut buffer), MF_BYCOMMAND);
            buffer.truncate(length.max(0) as usize);
            buffer
        }
    }
}

fn system_is_dark() -> bool {
    // Leave the native menu in charge of accessibility themes.
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let high_contrast = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&mut contrast as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok()
        && contrast.dwFlags.contains(HCF_HIGHCONTRASTON);
    !high_contrast
        && UISettings::new()
            .and_then(|settings| settings.GetColorValue(UIColorType::Foreground))
            .is_ok_and(|color| {
                2 * u32::from(color.R) + 5 * u32::from(color.G) + u32::from(color.B) > 8 * 128
            })
}

unsafe extern "system" fn menu_proc(
    owner: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // The subclass holds a pointer to a boxed state kept alive by StatusMenu.
    let state = unsafe { &*(data as *const MenuState) };
    unsafe {
        match message {
            WM_INITMENUPOPUP if lparam.0 >> 16 == 0 && wparam.0 == state.menu.0 as usize => {
                state.clear_popup_frame();
                let dark = system_is_dark();
                if dark {
                    state.refresh_font(owner);
                }
                state.set_dark(dark);
            }
            WM_UNINITMENUPOPUP if wparam.0 == state.menu.0 as usize => {
                state.clear_popup_frame();
            }
            WM_MEASUREITEM if wparam.0 == 0 && state.dark.get() => {
                let item = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                if item.CtlType == ODT_MENU {
                    if item.itemData == DIVIDER_ITEM {
                        item.itemWidth = 0;
                        item.itemHeight = state.scaled(11) as u32;
                        return LRESULT(1);
                    }
                    let dc = GetDC(Some(owner));
                    if !dc.is_invalid() {
                        let previous_font = SelectObject(dc, state.font());
                        let mut extent = SIZE::default();
                        let _ = GetTextExtentPoint32W(dc, &state.text(item.itemID), &mut extent);
                        SelectObject(dc, previous_font);
                        ReleaseDC(Some(owner), dc);
                        item.itemWidth =
                            (extent.cx + state.scaled(44)).max(state.scaled(184)) as u32;
                        item.itemHeight =
                            (extent.cy + state.scaled(10)).max(state.scaled(28)) as u32;
                        return LRESULT(1);
                    }
                }
            }
            WM_DRAWITEM if wparam.0 == 0 && state.dark.get() => {
                let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU && item.hwndItem.0 == state.menu.0 {
                    let popup = WindowFromDC(item.hDC);
                    if popup != state.popup.get() && style_popup_frame(popup, state.scaled(10)) {
                        state.popup.set(popup);
                    }
                    let saved = SaveDC(item.hDC);
                    if saved != 0 {
                        FillRect(item.hDC, &item.rcItem, state.background);
                        if item.itemData == DIVIDER_ITEM {
                            let mid = (item.rcItem.top + item.rcItem.bottom) / 2;
                            let bounds = RECT {
                                left: item.rcItem.left + state.scaled(10),
                                top: mid,
                                right: item.rcItem.right - state.scaled(10),
                                bottom: mid + state.scaled(1),
                            };
                            SetDCBrushColor(item.hDC, DIVIDER);
                            FillRect(item.hDC, &bounds, HBRUSH(GetStockObject(DC_BRUSH).0));
                            let _ = RestoreDC(item.hDC, saved);
                            return LRESULT(1);
                        }
                        if item.itemState.0 & ODS_SELECTED.0 != 0 {
                            SetDCBrushColor(item.hDC, SELECTION);
                            SelectObject(item.hDC, GetStockObject(DC_BRUSH));
                            SelectObject(item.hDC, GetStockObject(NULL_PEN));
                            let _ = RoundRect(
                                item.hDC,
                                item.rcItem.left + state.scaled(5),
                                item.rcItem.top + state.scaled(2),
                                item.rcItem.right - state.scaled(5),
                                item.rcItem.bottom - state.scaled(2),
                                state.scaled(8),
                                state.scaled(8),
                            );
                        }
                        SelectObject(item.hDC, state.font());
                        SetBkMode(item.hDC, TRANSPARENT);
                        let disabled = item.itemState.0 & (ODS_DISABLED.0 | ODS_GRAYED.0) != 0;
                        SetTextColor(item.hDC, if disabled { DISABLED_TEXT } else { TEXT });
                        let mut bounds = item.rcItem;
                        bounds.left += state.scaled(15);
                        DrawTextW(
                            item.hDC,
                            &mut state.text(item.itemID),
                            &mut bounds,
                            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                        );
                        let _ = RestoreDC(item.hDC, saved);
                        return LRESULT(1);
                    }
                }
            }
            _ => {}
        }
        DefSubclassProc(owner, message, wparam, lparam)
    }
}

unsafe fn style_popup_frame(popup: HWND, diameter: i32) -> bool {
    if popup.is_invalid() {
        return false;
    }
    let mut name = [0; 8];
    unsafe {
        if GetClassNameW(popup, &mut name) != 6 || &name[..6] != w!("#32768").as_wide() {
            return false;
        }
        if !GetWindowSubclass(popup, Some(popup_frame_proc), SUBCLASS_ID, None).as_bool()
            && SetWindowSubclass(popup, Some(popup_frame_proc), SUBCLASS_ID, 0).as_bool()
        {
            let mut bounds = RECT::default();
            if GetWindowRect(popup, &mut bounds).is_ok() {
                let region = CreateRoundRectRgn(
                    0,
                    0,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                    diameter,
                    diameter,
                );
                // Windows owns the region after a successful transfer.
                if !region.is_invalid() && SetWindowRgn(popup, Some(region), false) == 0 {
                    let _ = DeleteObject(region.into());
                }
            }
            paint_popup_frame(popup);
            return true;
        }
    }
    false
}

unsafe extern "system" fn popup_frame_proc(
    popup: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(popup, Some(popup_frame_proc), id);
        }
        let result = DefSubclassProc(popup, message, wparam, lparam);
        if message == WM_NCPAINT {
            paint_popup_frame(popup);
        }
        result
    }
}

unsafe fn paint_popup_frame(popup: HWND) {
    let mut bounds = RECT::default();
    unsafe {
        if GetWindowRect(popup, &mut bounds).is_err() {
            return;
        }
        bounds.right -= bounds.left;
        bounds.bottom -= bounds.top;
        bounds.left = 0;
        bounds.top = 0;
        let dc = GetWindowDC(Some(popup));
        if !dc.is_invalid() {
            SetDCBrushColor(dc, BORDER);
            FrameRect(dc, &bounds, HBRUSH(GetStockObject(DC_BRUSH).0));
            ReleaseDC(Some(popup), dc);
        }
    }
}
