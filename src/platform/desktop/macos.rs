pub(super) mod quit_key;

use gpui::{App, Application, Task, Window, WindowingRequest};
use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::taskbar_icon::{Backend, Change, Control};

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

pub(super) struct TaskbarIcon;

impl Backend for TaskbarIcon {
    fn configure_application(app: Application, hidden: bool) -> Application {
        if hidden {
            app.with_windowing(WindowingRequest::Headless)
        } else {
            app
        }
    }

    fn control(_: &Window) -> Option<Control> {
        Some(Control {
            label: "Hide Dock icon",
            help: "Keep Clipo available in the menu bar.",
        })
    }

    fn apply(hidden: bool, window: &Window, cx: &mut App) -> Task<Change> {
        use gpui::ActivationPolicy;
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

        let initiator = window.window_handle();
        let (sender, receiver) = async_channel::bounded(1);
        // AppKit may deactivate Clipo during the policy change. Defer until
        // after the click handler, then restore focus to its Settings window.
        cx.defer(move |cx| {
            let (policy, expected) = if hidden {
                (
                    ActivationPolicy::Accessory,
                    NSApplicationActivationPolicy::Accessory,
                )
            } else {
                (
                    ActivationPolicy::Regular,
                    NSApplicationActivationPolicy::Regular,
                )
            };
            cx.set_activation_policy(policy);
            let applied = MainThreadMarker::new().is_some_and(|main| {
                NSApplication::sharedApplication(main).activationPolicy() == expected
            });
            let result = if applied {
                cx.activate(true);
                let _ = initiator.update(cx, |_, window, _| window.activate_window());
                Ok(())
            } else {
                cx.set_activation_policy(if hidden {
                    ActivationPolicy::Regular
                } else {
                    ActivationPolicy::Accessory
                });
                Err("Could not update the Dock icon.")
            };
            let _ = sender.try_send(result);
        });
        cx.background_executor().spawn(async move {
            receiver
                .recv()
                .await
                .unwrap_or(Err("Could not update the Dock icon."))
        })
    }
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
