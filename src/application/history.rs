use std::sync::Arc;

use super::settings::MIB;
use std::path::{Path, PathBuf};
use tempfile::TempPath;
use url::Url;

pub(crate) const PAGE: usize = 64;

const ROW_CHARACTERS: usize = 100;
const PREVIEW_CHARACTERS: usize = 600;
const PREVIEW_LINES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EntryId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryKind {
    Text,
    Link,
    Files,
    Image,
}

#[derive(Clone)]
pub(crate) struct EntrySummary {
    pub id: EntryId,
    pub kind: EntryKind,
    pub row_preview: Arc<str>,
    pub preview: Arc<str>,
    pub preview_truncated: bool,
    pub byte_count: usize,
}

impl EntrySummary {
    pub fn new(id: EntryId, kind: EntryKind, text: &str) -> Self {
        // Count source characters too, so unprintable input cannot force a full scan.
        let mut source = text.chars();
        let mut bounded = source.by_ref().take(PREVIEW_CHARACTERS);
        let mut preview = String::new();
        let mut lines = 1;
        for character in &mut bounded {
            let character = match character {
                '\n' => '\n',
                '\r' | '\t' => ' ',
                character if !character.is_control() => character,
                _ => continue,
            };
            if character == '\n' {
                lines += 1;
            }
            if lines > PREVIEW_LINES {
                break;
            }
            preview.push(character);
        }
        let row: String = preview
            .chars()
            .take(ROW_CHARACTERS)
            .map(|character| if character == '\n' { ' ' } else { character })
            .collect();
        Self {
            id,
            kind,
            row_preview: row.into(),
            preview: preview.into(),
            preview_truncated: lines > PREVIEW_LINES || source.next().is_some(),
            byte_count: text.len(),
        }
    }
}

pub(crate) const MAX_IMAGE: usize = 64 * MIB;
pub(crate) const MAX_FILES: usize = 256;

pub(crate) enum ImageSource {
    Staged(TempPath),
    Saved(PathBuf),
}

impl ImageSource {
    pub fn path(&self) -> &Path {
        match self {
            Self::Staged(file) => file.as_ref(),
            Self::Saved(path) => path,
        }
    }
}

pub(crate) enum Payload {
    Text(String),
    Files(Vec<String>),
    Image {
        format: String,
        source: ImageSource,
        bytes: usize,
    },
}

pub(crate) fn file_path(url: &str) -> Option<PathBuf> {
    Url::parse(url).ok()?.to_file_path().ok()
}

pub(crate) fn display_files(urls: &[String]) -> String {
    urls.iter()
        .map(|url| {
            file_path(url)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| url.clone())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Payload {
    pub fn summary(&self, id: EntryId) -> EntrySummary {
        match self {
            Self::Text(text) => {
                let kind = if text.starts_with("https://") || text.starts_with("http://") {
                    EntryKind::Link
                } else {
                    EntryKind::Text
                };
                EntrySummary::new(id, kind, text)
            }
            Self::Files(urls) => {
                let mut summary = EntrySummary::new(id, EntryKind::Files, &display_files(urls));
                let first = urls
                    .first()
                    .and_then(|url| file_path(url))
                    .and_then(|path| path.file_name().map(|s| s.to_string_lossy().into_owned()))
                    .unwrap_or_else(|| "File".into());
                let mut name: String = first
                    .chars()
                    .take(ROW_CHARACTERS)
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                if urls.len() > 1 {
                    name.push_str(&format!(" +{}", urls.len() - 1));
                }
                summary.row_preview = name.into();
                summary.byte_count = urls.iter().map(String::len).sum();
                summary
            }
            Self::Image { format, bytes, .. } => {
                let label = format!(
                    "Image · {}",
                    format.trim_start_matches("public.").to_uppercase()
                );
                let mut summary = EntrySummary::new(id, EntryKind::Image, &label);
                summary.byte_count = *bytes;
                summary
            }
        }
    }
}

pub(crate) struct Capture {
    pub summary: EntrySummary,
    pub payload: Payload,
}

impl Capture {
    pub fn new(id: EntryId, payload: Payload) -> Self {
        Self {
            summary: payload.summary(id),
            payload,
        }
    }
}

#[derive(Default)]
pub(crate) struct Page {
    pub rows: Vec<EntrySummary>,
    pub more: bool,
}

pub(crate) struct HistoryResults {
    query: String,
    entries: Vec<EntryId>,
    selected_index: usize,
}

impl HistoryResults {
    pub fn new(entries: Vec<EntryId>) -> Self {
        Self {
            query: String::new(),
            entries,
            selected_index: 0,
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn entry_at(&self, index: usize) -> Option<EntryId> {
        self.entries.get(index).copied()
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_id().map(|_| self.selected_index)
    }

    pub fn selected_id(&self) -> Option<EntryId> {
        self.entry_at(self.selected_index)
    }

    pub fn select_entry(&mut self, index: usize, id: EntryId) -> bool {
        if self.entry_at(index) != Some(id) {
            return false;
        }
        self.selected_index = index;
        true
    }

    pub fn replace(&mut self, query: String, entries: Vec<EntryId>) {
        self.query = query;
        self.entries = entries;
        self.selected_index = 0;
    }

    pub fn move_selection(&mut self, delta: isize) {
        self.selected_index = self
            .selected_index
            .saturating_add_signed(delta)
            .min(self.entries.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_rows_cannot_select_a_different_entry_after_filtering() {
        let first = EntryId(1);
        let second = EntryId(2);
        let mut results = HistoryResults::new(vec![first, second]);

        results.move_selection(10);
        assert_eq!(results.selected_id(), Some(second));

        results.replace("first".to_owned(), vec![first]);
        assert!(!results.select_entry(0, second));
        assert_eq!(results.selected_id(), Some(first));

        results.replace("missing".to_owned(), Vec::new());
        results.move_selection(-1);
        assert_eq!(results.selected_index(), None);
    }

    #[test]
    fn preview_is_bounded_for_large_multibyte_payloads() {
        let text = "测试🙂".repeat(50_000);
        let entry = EntrySummary::new(EntryId(0), EntryKind::Text, &text);
        assert_eq!(entry.preview.chars().count(), PREVIEW_CHARACTERS);
        assert_eq!(entry.row_preview.chars().count(), ROW_CHARACTERS);
        assert_eq!(entry.byte_count, text.len());
        assert!(entry.preview_truncated);
    }

    #[test]
    fn preview_caps_lines_and_skips_control_characters() {
        let entry = EntrySummary::new(EntryId(0), EntryKind::Text, &"a\t\0b\n".repeat(100));
        assert_eq!(entry.preview.lines().count(), PREVIEW_LINES);
        assert!(entry.preview.starts_with("a b"));
        assert!(!entry.row_preview.contains('\n'));
        assert!(entry.preview_truncated);

        let entry = EntrySummary::new(
            EntryId(1),
            EntryKind::Text,
            &"\0".repeat(PREVIEW_CHARACTERS + 1),
        );
        assert!(entry.preview.is_empty());
        assert!(entry.preview_truncated);
    }
}
