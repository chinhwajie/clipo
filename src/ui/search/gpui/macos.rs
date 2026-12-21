use std::ptr::NonNull;

use async_channel::Sender;
use gpui::{App, NativeView, Window};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::{
    NSApplication, NSControl, NSControlTextEditingDelegate, NSEventModifierFlags, NSEventType,
    NSFont, NSSearchField, NSSearchFieldDelegate, NSTextFieldDelegate, NSTextInputClient,
    NSTextView,
};
use objc2_foundation::{NSNotification, NSString};

use crate::ui::shortcuts::{CloseWindow, FocusSearch, OpenSettings, QuitShortcut};

use super::{EditorState, HistoryKey, SearchCommand, native::ControlEvent};

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Sender<ControlEvent>]
    struct SearchDelegate;

    unsafe impl NSObjectProtocol for SearchDelegate {}
    unsafe impl NSTextFieldDelegate for SearchDelegate {}
    unsafe impl NSSearchFieldDelegate for SearchDelegate {}

    unsafe impl NSControlTextEditingDelegate for SearchDelegate {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, notification: &NSNotification) {
            if let Some(field) = notification.object().and_then(|object| object.downcast::<NSSearchField>().ok()) {
                self.publish(&field);
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn handle_command(&self, _: &NSControl, editor: &NSTextView, selector: Sel) -> bool {
            !editor.hasMarkedText()
                && editor_command(selector, editor).is_some_and(|command| {
                    self.ivars().try_send(ControlEvent::Command(command)).is_ok()
                })
        }
    }

    impl SearchDelegate {
        #[unsafe(method(searchAction:))]
        fn search_action(&self, field: &NSSearchField) {
            self.publish(field);
        }
    }
);

fn editor_command(selector: Sel, editor: &NSTextView) -> Option<SearchCommand> {
    let event = NSApplication::sharedApplication(MainThreadMarker::new()?)
        .currentEvent()
        .filter(|event| event.r#type() == NSEventType::KeyDown);
    let modifiers = event
        .as_ref()
        .map_or(NSEventModifierFlags::empty(), |event| {
            event.modifierFlags()
                & (NSEventModifierFlags::Command
                    | NSEventModifierFlags::Control
                    | NSEventModifierFlags::Option
                    | NSEventModifierFlags::Shift)
        });
    let page_modifier = modifiers == NSEventModifierFlags::Option;
    let boundary_modifier = modifiers == NSEventModifierFlags::Command;
    let key = match event.as_ref().map(|event| event.keyCode()) {
        Some(125) if page_modifier || boundary_modifier => HistoryKey::Down,
        Some(126) if page_modifier || boundary_modifier => HistoryKey::Up,
        Some(123) => HistoryKey::Left,
        Some(124) => HistoryKey::Right,
        _ => history_key(selector)?,
    };
    key.command(|| EditorState {
        has_text: !editor.string().is_empty(),
        modified: !modifiers.is_empty(),
        page_modifier,
        boundary_modifier,
    })
}

fn history_key(selector: Sel) -> Option<HistoryKey> {
    Some(if selector == sel!(moveUp:) {
        HistoryKey::Up
    } else if selector == sel!(moveDown:) {
        HistoryKey::Down
    } else if selector == sel!(insertNewline:) {
        HistoryKey::Enter
    } else if selector == sel!(cancelOperation:) || selector == sel!(complete:) {
        HistoryKey::Escape
    } else {
        return None;
    })
}

impl SearchDelegate {
    fn publish(&self, field: &NSSearchField) {
        let editor = field
            .currentEditor()
            .and_then(|editor| editor.downcast::<NSTextView>().ok());
        let query = match editor {
            Some(editor) if editor.hasMarkedText() => return,
            Some(editor) => editor.string(),
            None => field.stringValue(),
        };
        let _ = self
            .ivars()
            .try_send(ControlEvent::Commit(query.to_string()));
    }
}

pub(super) struct Control {
    pub view: NativeView,
    field: Retained<NSSearchField>,
    _delegate: Retained<SearchDelegate>,
}

impl Control {
    pub(super) fn attach(
        window: &mut Window,
        cx: &mut App,
        events: Sender<ControlEvent>,
    ) -> Option<Self> {
        let main = MainThreadMarker::new()?;
        let field = NSSearchField::new(main);
        field.setFont(Some(&NSFont::systemFontOfSize(12.)));
        field.setPlaceholderString(Some(&NSString::from_str("Search history…")));
        field.setMaximumRecents(0);
        // SAFETY: the allocated delegate is initialized exactly once.
        let delegate: Retained<SearchDelegate> =
            unsafe { msg_send![super(SearchDelegate::alloc(main).set_ivars(events)), init] };
        // SAFETY: Control keeps the weak target and delegate alive for the field's lifetime.
        unsafe {
            field.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            field.setTarget(Some(&delegate));
            field.setAction(Some(sel!(searchAction:)));
        }
        // SAFETY: the field is retained and has no superview. GPUI owns its placement,
        // focus routing, and attachment until the NativeView handle is released.
        let view = unsafe { NativeView::new(NonNull::from(&*field).cast(), window, cx) }.ok()?;
        view.reserve_action::<FocusSearch>();
        view.reserve_action::<OpenSettings>();
        view.reserve_action::<CloseWindow>();
        view.reserve_action::<QuitShortcut>();
        Some(Self {
            view,
            field,
            _delegate: delegate,
        })
    }

    pub(super) fn composing(&self) -> bool {
        self.field
            .currentEditor()
            .and_then(|editor| editor.downcast::<NSTextView>().ok())
            .is_some_and(|editor| editor.hasMarkedText())
    }

    pub(super) fn clear(&self) {
        let empty = NSString::from_str("");
        self.field.setStringValue(&empty);
        if let Some(editor) = self.field.currentEditor() {
            editor.setString(&empty);
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        // SAFETY: the field and its weak target still belong to this control.
        unsafe {
            self.field.setDelegate(None);
            self.field.setTarget(None);
        }
    }
}
