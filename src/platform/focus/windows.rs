use ::windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow},
};

#[derive(Clone)]
pub(crate) struct ExternalApplication {
    hwnd: isize,
    pid: u32,
}

impl ExternalApplication {
    pub fn capture_foreground() -> Option<Self> {
        // The foreground window handle comes from the OS. Store its owning PID
        // as well so a subsequently reused HWND cannot receive focus.
        unsafe {
            let hwnd = GetForegroundWindow();
            let mut pid = 0;
            if hwnd.is_invalid()
                || GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0
                || pid == std::process::id()
            {
                return None;
            }
            Some(Self {
                hwnd: hwnd.0 as isize,
                pid,
            })
        }
    }

    pub fn restore_focus(self) {
        unsafe {
            let active = GetForegroundWindow();
            let mut owner = 0;
            if !active.is_invalid()
                && GetWindowThreadProcessId(active, Some(&mut owner)) != 0
                && owner != std::process::id()
            {
                return;
            }
            let previous = HWND(self.hwnd as *mut _);
            if GetWindowThreadProcessId(previous, Some(&mut owner)) != 0 && owner == self.pid {
                let _ = SetForegroundWindow(previous);
            }
        }
    }
}
