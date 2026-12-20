use std::{
    cell::Cell,
    ptr::{self, NonNull},
    rc::Rc,
    time::Instant,
};

use async_channel::Sender;
use block2::RcBlock;
use gpui::Window;
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags, NSEventType};

use super::appkit_window;

pub(crate) enum QuitKeyEvent {
    Pressed(Instant),
    Released,
}

struct KeyState {
    enabled: Cell<bool>,
    held: Cell<Option<(u16, Instant)>>,
}

pub(crate) struct QuitKeyMonitor {
    monitor: Retained<AnyObject>,
    state: Rc<KeyState>,
}

impl QuitKeyMonitor {
    pub(crate) fn install(
        window: &Window,
        enabled: bool,
        sender: Sender<QuitKeyEvent>,
    ) -> Option<Self> {
        let window = appkit_window(window)?;
        let state = Rc::new(KeyState {
            enabled: Cell::new(enabled),
            held: Cell::new(None),
        });
        let key = state.clone();

        // Monitor the shortcut before AppKit dispatches to the menu, GPUI, or
        // the search field's native editor. Install and remove it on the main thread.
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit lends the event for the duration of the local monitor.
            let native = unsafe { event.as_ref() };
            if !key.enabled.get() || !window.isKeyWindow() {
                return event.as_ptr();
            }

            let modifiers = native.modifierFlags()
                & (NSEventModifierFlags::Command
                    | NSEventModifierFlags::Control
                    | NSEventModifierFlags::Option
                    | NSEventModifierFlags::Shift);
            let command_only = modifiers == NSEventModifierFlags::Command;
            match native.r#type() {
                NSEventType::KeyDown
                    if command_only
                        && native
                            .charactersIgnoringModifiers()
                            .is_some_and(|text| text.to_string().eq_ignore_ascii_case("q")) =>
                {
                    if !native.isARepeat() && key.held.get().is_none() {
                        let pressed = Instant::now();
                        key.held.set(Some((native.keyCode(), pressed)));
                        let _ = sender.try_send(QuitKeyEvent::Pressed(pressed));
                    }
                    return ptr::null_mut();
                }
                NSEventType::KeyUp
                    if key
                        .held
                        .get()
                        .is_some_and(|(code, _)| code == native.keyCode()) =>
                {
                    key.held.set(None);
                    let _ = sender.try_send(QuitKeyEvent::Released);
                    return ptr::null_mut();
                }
                NSEventType::FlagsChanged if !command_only && key.held.take().is_some() => {
                    let _ = sender.try_send(QuitKeyEvent::Released);
                }
                NSEventType::LeftMouseDown
                | NSEventType::RightMouseDown
                | NSEventType::OtherMouseDown
                    if key.held.take().is_some() =>
                {
                    let _ = sender.try_send(QuitKeyEvent::Released);
                }
                _ => {}
            }
            event.as_ptr()
        });

        // SAFETY: the handler passes through AppKit's live event or consumes it.
        let monitor = unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown
                    | NSEventMask::KeyUp
                    | NSEventMask::FlagsChanged
                    | NSEventMask::LeftMouseDown
                    | NSEventMask::RightMouseDown
                    | NSEventMask::OtherMouseDown,
                &handler,
            )
        }?;
        Some(Self { monitor, state })
    }

    pub(crate) fn is_held(&self, pressed: Instant) -> bool {
        self.state
            .held
            .get()
            .is_some_and(|(_, time)| time == pressed)
    }

    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.state.enabled.set(enabled);
        if !enabled {
            self.cancel();
        }
    }

    pub(crate) fn cancel(&self) {
        self.state.held.set(None);
    }
}

impl Drop for QuitKeyMonitor {
    fn drop(&mut self) {
        // SAFETY: this is the token returned by AppKit for the local monitor.
        unsafe { NSEvent::removeMonitor(&self.monitor) };
    }
}
