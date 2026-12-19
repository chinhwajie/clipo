#[cfg(target_os = "macos")]
use objc2::{
    MainThreadMarker,
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
    sel,
};
#[cfg(target_os = "macos")]
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSRunningApplication, NSWorkspace,
    NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSNotification, NSNotificationCenter};

#[cfg(target_os = "windows")]
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow},
};

#[derive(Clone)]
pub(crate) struct ExternalApplication {
    #[cfg(target_os = "macos")]
    application: Retained<NSRunningApplication>,
    #[cfg(target_os = "windows")]
    hwnd: isize,
    #[cfg(target_os = "windows")]
    pid: u32,
}

impl ExternalApplication {
    #[cfg(target_os = "macos")]
    pub fn capture_foreground() -> Option<Self> {
        Self::external(NSWorkspace::sharedWorkspace().frontmostApplication()?)
    }

    #[cfg(target_os = "macos")]
    fn external(application: Retained<NSRunningApplication>) -> Option<Self> {
        let current = NSRunningApplication::currentApplication();
        (!application.isEqual(Some(&current))).then_some(Self { application })
    }

    #[cfg(target_os = "macos")]
    pub fn is_same_app(&self, other: &Self) -> bool {
        self.application.isEqual(Some(&other.application))
    }

    #[cfg(target_os = "macos")]
    pub fn restore_focus(self) {
        let Some(active) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
            return;
        };
        if !active.isEqual(Some(&NSRunningApplication::currentApplication())) {
            return;
        }
        let Some(marker) = MainThreadMarker::new() else {
            return;
        };
        // Explicitly yield before the activation request on macOS 14 and newer.
        let app = NSApplication::sharedApplication(marker);
        if app.respondsToSelector(sel!(yieldActivationToApplication:)) {
            app.yieldActivationToApplication(&self.application);
        }
        self.application
            .activateWithOptions(NSApplicationActivationOptions::empty());
    }

    #[cfg(target_os = "windows")]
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

    #[cfg(target_os = "windows")]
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

    #[cfg(target_os = "linux")]
    pub fn capture_foreground() -> Option<Self> {
        None
    }

    #[cfg(target_os = "linux")]
    pub fn restore_focus(self) {}
}

#[cfg(target_os = "macos")]
pub(super) struct ApplicationActivationObserver {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

#[cfg(target_os = "macos")]
impl ApplicationActivationObserver {
    pub fn new(on_activation: impl Fn(ExternalApplication) + Send + Sync + 'static) -> Self {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let callback =
            block2::RcBlock::new(move |notification: std::ptr::NonNull<NSNotification>| {
                // The notification is borrowed for this callback. Use the app in
                // the payload because the foreground-app property can still lag it.
                let notification = unsafe { notification.as_ref() };
                let Some(application) = notification
                    .userInfo()
                    .and_then(|info| info.objectForKey(unsafe { NSWorkspaceApplicationKey }))
                    .and_then(|value| value.downcast::<NSRunningApplication>().ok())
                    .and_then(ExternalApplication::external)
                else {
                    return;
                };
                on_activation(application);
            });
        // The workspace owns a copy of this block. Its capture is Send + Sync,
        // and it only forwards application identities through the desktop event channel.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceDidActivateApplicationNotification),
                None,
                None,
                &callback,
            )
        };
        Self { center, token }
    }
}

#[cfg(target_os = "macos")]
impl Drop for ApplicationActivationObserver {
    fn drop(&mut self) {
        // This token was registered with this notification center.
        let observer: &objc2::runtime::AnyObject = (*self.token).as_ref();
        unsafe { self.center.removeObserver(observer) };
    }
}
