use objc2::{
    MainThreadMarker,
    rc::Retained,
    runtime::{NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSRunningApplication, NSWorkspace,
    NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};

#[derive(Clone)]
pub(crate) struct ExternalApplication {
    application: Retained<NSRunningApplication>,
}

impl ExternalApplication {
    pub fn capture_foreground() -> Option<Self> {
        Self::external(NSWorkspace::sharedWorkspace().frontmostApplication()?)
    }

    fn external(application: Retained<NSRunningApplication>) -> Option<Self> {
        let current = NSRunningApplication::currentApplication();
        (!application.isEqual(Some(&current))).then_some(Self { application })
    }

    pub fn is_same_app(&self, other: &Self) -> bool {
        self.application.isEqual(Some(&other.application))
    }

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
}

pub(crate) fn composition_input_source() -> bool {
    use core_foundation::base::{CFEqual, CFType, CFTypeRef, TCFType};
    use std::ffi::c_void;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardInputSource() -> CFTypeRef;
        fn TISGetInputSourceProperty(source: CFTypeRef, key: CFTypeRef) -> *const c_void;
        static kTISPropertyInputSourceType: CFTypeRef;
        static kTISTypeKeyboardInputMode: CFTypeRef;
    }

    // SAFETY: The input source is a retained TIS object and its type property
    // remains valid for as long as that object is retained.
    unsafe {
        let source = TISCopyCurrentKeyboardInputSource();
        if source.is_null() {
            return false;
        }
        let source = CFType::wrap_under_create_rule(source);
        let kind = TISGetInputSourceProperty(source.as_CFTypeRef(), kTISPropertyInputSourceType);
        !kind.is_null() && CFEqual(kind, kTISTypeKeyboardInputMode) != 0
    }
}

pub(in crate::platform) struct ApplicationActivationObserver {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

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

impl Drop for ApplicationActivationObserver {
    fn drop(&mut self) {
        // This token was registered with this notification center.
        let observer: &objc2::runtime::AnyObject = (*self.token).as_ref();
        unsafe { self.center.removeObserver(observer) };
    }
}
