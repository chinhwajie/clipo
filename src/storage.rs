use crate::application::{
    history::{EntryId, EntryKind, EntrySummary, HistorySource},
    settings::SearchMode,
};

struct SampleEntry {
    summary: EntrySummary,
    payload: &'static str,
    search_key: String,
}

/// In-memory store for the draft. The history view gets summaries and resolves a
/// payload only when the user explicitly copies that entry.
pub(crate) struct SampleHistory {
    entries: Vec<SampleEntry>,
}

impl SampleHistory {
    pub fn new() -> Self {
        use EntryKind::{Code, Link, Text};
        let samples = [
            (Code, "cargo run --locked"),
            (
                Text,
                "Shipping checklist\n\nConfirm light and dark appearance.\nCheck keyboard navigation.\nReview Linux window sizing.",
            ),
            (Link, "https://gpui.rs/docs/"),
            (Text, "明天确认设置页、键盘导航和快捷键录制。"),
            (Code, "git status --short --branch"),
            (Text, "The user guide is ready for review."),
            (Link, "https://www.rust-lang.org/learn"),
            (Text, "Design review · Thursday at 10:00"),
            (Code, "cargo fmt --check"),
            (Text, "Use the plain-text version in the release notes."),
            (Link, "https://doc.rust-lang.org/book/"),
            (Text, "Window launch and search are separate operations."),
            (Code, "git diff --check"),
            (Text, "Release checklist"),
            (Text, "Collect platform feedback before packaging."),
        ];
        let entries = samples
            .into_iter()
            .enumerate()
            .map(|(index, (kind, payload))| SampleEntry {
                summary: EntrySummary::new(EntryId(index as u64), kind, payload),
                payload,
                search_key: payload.to_lowercase(),
            })
            .collect();
        Self { entries }
    }

    fn entry(&self, id: EntryId) -> Option<&SampleEntry> {
        self.entries.get(usize::try_from(id.0).ok()?)
    }
}

impl HistorySource for SampleHistory {
    fn search(&self, query: &str, mode: SearchMode) -> Vec<EntryId> {
        let query = query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|entry| mode.matches(&entry.search_key, &query))
            .map(|entry| entry.summary.id)
            .collect()
    }

    fn summary(&self, id: EntryId) -> Option<&EntrySummary> {
        self.entry(id).map(|entry| &entry.summary)
    }

    fn text(&self, id: EntryId) -> Option<&str> {
        self.entry(id).map(|entry| entry.payload)
    }
}
