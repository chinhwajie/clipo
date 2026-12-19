#[cfg(any(test, target_os = "macos", target_os = "windows"))]
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};

#[cfg(any(target_os = "macos", target_os = "windows"))]
use crate::core::settings::MIB;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tempfile::TempPath;
use url::Url;

pub(crate) const PAGE: usize = 64;

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
const ROW_CHARACTERS: usize = 100;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
const PREVIEW_CHARACTERS: usize = 600;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
const PREVIEW_LINES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    pub copy_order: u64,
    pub kind: EntryKind,
    pub row_preview: Arc<str>,
    pub preview: Arc<str>,
    pub preview_truncated: bool,
    pub byte_count: usize,
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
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
            copy_order: id.0,
            kind,
            row_preview: row.into(),
            preview: preview.into(),
            preview_truncated: lines > PREVIEW_LINES || source.next().is_some(),
            byte_count: text.len(),
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) const MAX_IMAGE: usize = 64 * MIB;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) const MAX_FILES: usize = 256;

pub(crate) enum ImageSource {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    Staged(TempPath),
    Saved(PathBuf),
}

impl ImageSource {
    pub fn path(&self) -> &Path {
        match self {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Self::Staged(file) => file.as_ref(),
            Self::Saved(path) => path,
        }
    }

    pub(super) fn staged_path(&self) -> Option<&Path> {
        match self {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Self::Staged(file) => Some(file.as_ref()),
            Self::Saved(_) => None,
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

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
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
    pub payload: Arc<Payload>,
    pub superseded: Vec<EntryId>,
    pub copied_ms: u64,
}

#[cfg(any(test, target_os = "macos", target_os = "windows"))]
impl Capture {
    pub fn new(id: EntryId, payload: impl Into<Arc<Payload>>) -> Self {
        let payload = payload.into();
        Self {
            summary: payload.summary(id),
            payload,
            superseded: Vec::new(),
            copied_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
        }
    }
}

/// Overlay newer pending copies on committed rows without showing the same ID twice.
pub(crate) fn pending_overlay<'a>(
    entries: impl DoubleEndedIterator<Item = &'a Arc<Capture>>,
) -> (Vec<&'a Capture>, HashSet<EntryId>) {
    let mut covered = HashSet::new();
    let mut visible = Vec::new();
    for entry in entries.rev() {
        if covered.insert(entry.summary.id) {
            visible.push(entry.as_ref());
        }
        covered.extend(entry.superseded.iter().copied());
    }
    (visible, covered)
}

#[derive(Default)]
pub(crate) struct Page {
    pub rows: Vec<EntrySummary>,
    pub more: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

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
