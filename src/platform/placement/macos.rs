use std::{ffi::c_void, ptr};

use accessibility_sys::{
    AXIsProcessTrusted, AXUIElementCopyAttributeValue, AXUIElementCopyParameterizedAttributeValue,
    AXUIElementCreateSystemWide, AXUIElementGetPid, AXUIElementGetTypeID,
    AXUIElementSetMessagingTimeout, AXValueGetTypeID, AXValueGetValue,
    kAXBoundsForRangeParameterizedAttribute, kAXErrorSuccess, kAXFocusedUIElementAttribute,
    kAXSelectedTextRangeAttribute, kAXValueTypeCFRange, kAXValueTypeCGRect,
};
use core_foundation::{
    base::{CFRange, CFType, CFTypeRef, TCFType},
    string::CFString,
};
use gpui::{Bounds, Pixels, Point, Window, point, px, size};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSEvent, NSScreen, NSView, NSWindow, NSWindowButton, NSWindowStyleMask};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::{beside_caret, beside_pointer};

pub(super) type Probe = Bounds<Pixels>;

pub(super) fn pointer() -> Option<Point<Pixels>> {
    let screens = NSScreen::screens(MainThreadMarker::new()?);
    let height = screens.firstObject()?.frame().size.height;
    let point_in_appkit = NSEvent::mouseLocation();
    Some(point(
        px(point_in_appkit.x as f32),
        px((height - point_in_appkit.y) as f32),
    ))
}

pub(super) fn probe() -> Option<Probe> {
    // The system-wide element and values from the copy APIs each transfer a
    // retained Core Foundation reference. No permission prompt is requested here.
    unsafe {
        if !AXIsProcessTrusted() {
            return None;
        }
        let system = owned(AXUIElementCreateSystemWide().cast())?;
        AXUIElementSetMessagingTimeout(system.as_CFTypeRef().cast_mut().cast(), 0.025);

        let mut focused = ptr::null();
        let attribute = CFString::new(kAXFocusedUIElementAttribute);
        if AXUIElementCopyAttributeValue(
            system.as_CFTypeRef().cast_mut().cast(),
            attribute.as_concrete_TypeRef(),
            &mut focused,
        ) != kAXErrorSuccess
        {
            return None;
        }
        let focused = owned(focused)?;
        if focused.type_of() != AXUIElementGetTypeID() {
            return None;
        }
        let element = focused.as_CFTypeRef().cast_mut().cast();
        let mut pid = 0;
        if AXUIElementGetPid(element, &mut pid) != kAXErrorSuccess
            || pid as u32 == std::process::id()
        {
            return None;
        }
        AXUIElementSetMessagingTimeout(element, 0.025);

        let mut selected = ptr::null();
        let attribute = CFString::new(kAXSelectedTextRangeAttribute);
        if AXUIElementCopyAttributeValue(element, attribute.as_concrete_TypeRef(), &mut selected)
            != kAXErrorSuccess
        {
            return None;
        }
        let selected = owned(selected)?;
        let mut range = CFRange {
            location: 0,
            length: 0,
        };
        if selected.type_of() != AXValueGetTypeID()
            || !AXValueGetValue(
                selected.as_CFTypeRef().cast_mut().cast(),
                kAXValueTypeCFRange,
                (&mut range as *mut CFRange).cast(),
            )
            || range.location < 0
            || range.length != 0
        {
            return None;
        }

        let mut result = ptr::null();
        let attribute = CFString::new(kAXBoundsForRangeParameterizedAttribute);
        if AXUIElementCopyParameterizedAttributeValue(
            element,
            attribute.as_concrete_TypeRef(),
            selected.as_CFTypeRef(),
            &mut result,
        ) != kAXErrorSuccess
        {
            return None;
        }
        let result = owned(result)?;
        let mut rect = objc2_foundation::NSRect::default();
        if result.type_of() != AXValueGetTypeID()
            || !AXValueGetValue(
                result.as_CFTypeRef().cast_mut().cast(),
                kAXValueTypeCGRect,
                (&mut rect as *mut objc2_foundation::NSRect).cast::<c_void>(),
            )
            || ![
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ]
            .into_iter()
            .all(f64::is_finite)
        {
            return None;
        }
        Some(Bounds::new(
            point(px(rect.origin.x as f32), px(rect.origin.y as f32)),
            size(px(rect.size.width as f32), px(rect.size.height as f32)),
        ))
    }
}

unsafe fn owned(value: CFTypeRef) -> Option<CFType> {
    (!value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
}

pub(super) fn enable_resize(window: &Window) {
    let Some(window) = appkit_window(window) else {
        return;
    };

    // GPUI omits this mask when the native title bar is absent.
    window.setStyleMask(window.styleMask() | NSWindowStyleMask::Resizable);
    for kind in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = window.standardWindowButton(kind) {
            button.setHidden(true);
        }
    }
}

pub(super) fn apply(window: &mut Window, pointer: Option<Point<Pixels>>, caret: Option<&Probe>) {
    let Some(marker) = MainThreadMarker::new() else {
        return;
    };
    let screens = NSScreen::screens(marker);
    let Some(primary) = screens.firstObject() else {
        return;
    };
    let height = primary.frame().size.height;

    let convert = |frame: objc2_foundation::NSRect| {
        Bounds::new(
            point(
                px(frame.origin.x as f32),
                px((height - frame.origin.y - frame.size.height) as f32),
            ),
            size(px(frame.size.width as f32), px(frame.size.height as f32)),
        )
    };
    let area_at = |anchor: Point<Pixels>| {
        screens
            .iter()
            .find(|screen| convert(screen.frame()).contains(&anchor))
            .map(|screen| convert(screen.visibleFrame()))
    };

    let popup = window.bounds().size;
    let chosen = caret
        .and_then(|caret| beside_caret(*caret, area_at(caret.origin)?, popup))
        .or_else(|| {
            let pointer = pointer?;
            Some(beside_pointer(pointer, area_at(pointer)?, popup))
        });
    let (Some(chosen), Some(window)) = (chosen, appkit_window(window)) else {
        return;
    };
    let mut frame = window.frame();
    frame.origin.x = chosen.left().as_f32() as f64;
    frame.origin.y = height - chosen.bottom().as_f32() as f64;
    frame.size.width = chosen.size.width.as_f32() as f64;
    frame.size.height = chosen.size.height.as_f32() as f64;
    window.setFrame_display(frame, false);
}

fn appkit_window(window: &Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // GPUI lends its live NSView on the UI thread, and AppKit retains the window
    // returned to the caller.
    let view = unsafe { &*handle.ns_view.cast::<NSView>().as_ptr() };
    view.window()
}
