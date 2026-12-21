use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

const MAX_QUERY_CHARACTERS: usize = 160;

pub(super) enum CaretMove {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

/// Selection and composition ranges use UTF-8 byte offsets internally.
/// The platform input handlers convert their UTF-16 ranges at the boundary.
#[derive(Default)]
pub(super) struct QueryBuffer {
    text: String,
    anchor: usize,
    caret: usize,
    marked: Option<Range<usize>>,
}

impl QueryBuffer {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn selection_is_reversed(&self) -> bool {
        self.caret < self.anchor
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn clear_mark(&mut self) {
        self.marked = None;
    }

    pub fn set_selection(&mut self, selection: Range<usize>) {
        self.anchor = selection.start;
        self.caret = selection.end;
    }

    pub fn select_all(&mut self) {
        self.set_selection(0..self.text.len());
    }

    pub fn move_caret_to(&mut self, offset: usize, extend: bool) {
        self.caret = offset;
        if !extend {
            self.anchor = offset;
        }
    }

    pub fn move_caret(&mut self, direction: CaretMove, extend: bool) {
        let selection = self.selection();
        let offset = match direction {
            CaretMove::Start | CaretMove::End | CaretMove::WordLeft | CaretMove::WordRight => {
                self.boundary(direction)
            }
            CaretMove::Left if !extend && !selection.is_empty() => selection.start,
            CaretMove::Right if !extend && !selection.is_empty() => selection.end,
            CaretMove::Left => self.previous_boundary(),
            CaretMove::Right => self.next_boundary(),
        };
        self.move_caret_to(offset, extend);
    }

    pub fn delete(&mut self, direction: CaretMove) {
        if self.selection().is_empty() {
            self.anchor = self.boundary(direction);
        }
        self.replace(None, "");
    }

    fn boundary(&self, direction: CaretMove) -> usize {
        match direction {
            CaretMove::Start => 0,
            CaretMove::End => self.text.len(),
            CaretMove::Left => self.previous_boundary(),
            CaretMove::Right => self.next_boundary(),
            CaretMove::WordLeft => self.text[..self.caret]
                .split_word_bound_indices()
                .rev()
                .find(|(_, part)| !part.chars().all(char::is_whitespace))
                .map_or(0, |(start, _)| start),
            CaretMove::WordRight => self.text[self.caret..]
                .split_word_bound_indices()
                .find(|(_, part)| !part.chars().all(char::is_whitespace))
                .map_or(self.text.len(), |(start, part)| {
                    self.caret + start + part.len()
                }),
        }
    }

    pub fn replace(&mut self, range_utf16: Option<Range<usize>>, text: &str) {
        self.insert(range_utf16, text);
        self.clear_mark();
    }

    pub fn replace_and_mark(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selection_utf16: Option<Range<usize>>,
    ) {
        let inserted = self.insert(range_utf16, text);
        if let Some(selection) = selection_utf16 {
            let inserted_utf16 = self.to_utf16(inserted.clone());
            let start = inserted_utf16
                .start
                .saturating_add(selection.start)
                .min(inserted_utf16.end);
            let end = inserted_utf16
                .start
                .saturating_add(selection.end)
                .min(inserted_utf16.end);
            self.anchor = self.byte_offset(start);
            self.caret = self.byte_offset(end);
        }
        self.marked = (!inserted.is_empty()).then_some(inserted);
    }

    pub fn to_bytes(&self, range: Range<usize>) -> Range<usize> {
        self.byte_offset(range.start)..self.byte_offset(range.end.max(range.start))
    }

    pub fn to_utf16(&self, range: Range<usize>) -> Range<usize> {
        self.utf16_offset(range.start)..self.utf16_offset(range.end)
    }

    pub fn utf16_offset(&self, byte_offset: usize) -> usize {
        self.text[..byte_offset].encode_utf16().count()
    }

    fn byte_offset(&self, utf16_offset: usize) -> usize {
        let mut units = 0;
        for (byte, character) in self.text.char_indices() {
            units += character.len_utf16();
            if units > utf16_offset {
                return byte;
            }
        }
        self.text.len()
    }

    fn previous_boundary(&self) -> usize {
        self.text[..self.caret]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next_boundary(&self) -> usize {
        self.text[self.caret..]
            .graphemes(true)
            .next()
            .map_or(self.caret, |grapheme| self.caret + grapheme.len())
    }

    fn insert(&mut self, range_utf16: Option<Range<usize>>, text: &str) -> Range<usize> {
        let range = range_utf16
            .map(|range| self.to_bytes(range))
            .or_else(|| self.marked())
            .unwrap_or_else(|| self.selection());
        let remaining = self.text.chars().count() - self.text[range.clone()].chars().count();
        let insertion: String = text
            .chars()
            .take(MAX_QUERY_CHARACTERS - remaining)
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect();

        let end = range.start + insertion.len();
        self.text.replace_range(range.clone(), &insertion);
        self.move_caret_to(end, false);
        range.start..end
    }
}

#[cfg(test)]
mod tests {
    use super::{CaretMove, QueryBuffer};

    #[test]
    fn deletes_by_word_line_and_whole_grapheme() {
        let mut buffer = QueryBuffer::default();
        buffer.replace(None, "前缀 alpha beta   ");
        buffer.delete(CaretMove::WordLeft);
        assert_eq!(buffer.text(), "前缀 alpha ");
        buffer.move_caret_to("前缀 ".len(), false);
        buffer.delete(CaretMove::Start);
        assert_eq!(buffer.text(), "alpha ");
        buffer.move_caret(CaretMove::End, false);
        buffer.replace(None, "👩‍💻");
        buffer.delete(CaretMove::Left);
        assert_eq!(buffer.text(), "alpha ");

        buffer.set_selection(1..4);
        buffer.delete(CaretMove::WordLeft);
        assert_eq!(buffer.text(), "aa ");
    }

    #[test]
    fn composition_replaces_only_the_marked_text_between_unicode_characters() {
        let mut buffer = QueryBuffer::default();
        buffer.replace(None, "🙂a");
        buffer.set_selection(buffer.to_bytes(2..2));
        buffer.replace_and_mark(None, "ni", Some(2..2));
        assert_eq!(buffer.text(), "🙂nia");
        assert_eq!(buffer.to_utf16(buffer.marked().unwrap()), 2..4);

        buffer.replace(None, "你");
        assert_eq!(buffer.text(), "🙂你a");
        assert_eq!(buffer.to_utf16(buffer.selection()), 3..3);
        assert!(buffer.marked().is_none());
    }
}
