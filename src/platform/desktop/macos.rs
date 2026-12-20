pub(super) mod quit_key;

use gpui::{App, Window};
use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub(crate) fn prepare_text_input() {
    use objc2::{
        MainThreadMarker, msg_send,
        runtime::{AnyClass, AnyObject},
    };

    // Create GPUI's AppKit subclass before GPUI queries the keyboard layout.
    // Otherwise nonactivating panels can receive plain keystrokes from an IME
    // instead of marked text. See zed-industries/gpui#134.
    if MainThreadMarker::new().is_some()
        && let Some(class) = AnyClass::get(c"GPUIApplication")
    {
        // SAFETY: GPUI registers this NSApplication subclass before main.
        // AppKit owns the singleton and this runs on the main thread.
        let _: *mut AnyObject = unsafe { msg_send![class, sharedApplication] };
    }
}

pub(crate) fn set_dock_icon_hidden(hidden: bool, window: &gpui::Window, cx: &mut App) {
    use gpui::ActivationPolicy;

    // AppKit can deactivate the app when its Dock policy changes. Keep the
    // settings window that initiated the change visible and key.
    window.defer(cx, move |window, cx| {
        cx.set_activation_policy(if hidden {
            ActivationPolicy::Accessory
        } else {
            ActivationPolicy::Regular
        });
        cx.activate(true);
        window.activate_window();
    });
}

pub(super) fn set_unbundled_application_icon() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{NSBundle, NSData, NSString};

    // Packaged builds already declare Clipo.icns in Info.plist.
    if NSBundle::mainBundle()
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleIconFile"))
        .is_some()
    {
        return;
    }
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/clipo-icon-256.png"
    )));
    let Some(icon) = NSImage::initWithData(main_thread.alloc::<NSImage>(), &data) else {
        return;
    };
    let app = NSApplication::sharedApplication(main_thread);
    // SAFETY: AppKit is called on the main thread with an owned NSImage.
    unsafe { app.setApplicationIconImage(Some(&icon)) };
}

pub(in crate::platform) fn appkit_window(window: &Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // GPUI lends its live NSView on the UI thread, and AppKit retains the window
    // returned to the caller.
    let view = unsafe { &*handle.ns_view.cast::<NSView>().as_ptr() };
    view.window()
}
