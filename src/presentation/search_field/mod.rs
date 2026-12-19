mod buffer;
mod drawing;

use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, EventEmitter, FocusHandle, KeyDownEvent,
    MouseDownEvent, Pixels, Point, UTF16Selection, Window,
};

use buffer::{CaretMove, QueryBuffer};
use drawing::SearchLineLayout;

pub(super) struct QueryChanged;
impl EventEmitter<QueryChanged> for SearchField {}

pub(super) struct SearchField {
    focus: FocusHandle,
    buffer: QueryBuffer,
    layout: Option<SearchLineLayout>,
}

impl SearchField {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            buffer: QueryBuffer::default(),
            layout: None,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut gpui::App) {
        self.focus.focus(window, cx);
    }

    pub fn query(&self) -> &str {
        self.buffer.text()
    }

    pub fn composing(&self) -> bool {
        self.buffer.marked().is_some()
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.query().is_empty() {
            self.replace_text_in_range(
                Some(0..self.query().encode_utf16().count()),
                "",
                window,
                cx,
            );
        }
    }

    fn notify_text_change(&self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.emit(QueryChanged);
        cx.notify();
    }

    fn handle_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.composing() {
            return;
        }
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        let primary = if cfg!(target_os = "macos") {
            modifiers.platform
        } else {
            modifiers.control
        };

        match (primary, key.key.as_str()) {
            (true, "a") => self.buffer.select_all(),
            (true, "c" | "x") => {
                let selection = self.buffer.selection();
                if !selection.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        self.query()[selection].to_owned(),
                    ));
                    if key.key == "x" {
                        self.replace_text_in_range(None, "", window, cx);
                    }
                }
            }
            (true, "v") => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.replace_text_in_range(None, &text, window, cx);
                }
            }
            (false, "backspace" | "delete") => {
                self.buffer.delete(key.key == "backspace");
                self.layout = None;
                self.notify_text_change(window, cx);
            }
            (_, "left") => self.buffer.move_caret(CaretMove::Left, modifiers.shift),
            (_, "right") => self.buffer.move_caret(CaretMove::Right, modifiers.shift),
            (_, "home") => self.buffer.move_caret(CaretMove::Start, modifiers.shift),
            (_, "end") => self.buffer.move_caret(CaretMove::End, modifiers.shift),
            _ => return,
        }
        window.notify_text_selection_changed(&self.focus);
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        window.request_virtual_keyboard();
        if let Some(index) = self.byte_at(event.position) {
            self.buffer.move_caret_to(index, event.modifiers.shift);
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }

    fn byte_at(&self, position: Point<Pixels>) -> Option<usize> {
        self.layout
            .as_ref()
            .map(|layout| layout.byte_at(position).min(self.query().len()))
    }
}

impl EntityInputHandler for SearchField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.buffer.to_bytes(range);
        *actual = Some(self.buffer.to_utf16(range.clone()));
        Some(self.query()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buffer.to_utf16(self.buffer.selection()),
            reversed: self.buffer.selection_is_reversed(),
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer.set_selection(self.buffer.to_bytes(range));
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buffer
            .marked()
            .map(|range| self.buffer.to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.clear_mark();
        self.notify_text_change(window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer.replace(range, text);
        self.layout = None;
        self.notify_text_change(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.buffer.replace_and_mark(range, text, selection);
        self.layout = None;
        self.notify_text_change(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        Some(layout.range_bounds(self.buffer.to_bytes(range), bounds))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.byte_at(point)
            .map(|index| self.buffer.utf16_offset(index))
    }
}
