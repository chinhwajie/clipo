use serde::{Deserialize, Serialize};

pub(crate) const MIB: usize = 1024 * 1024;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SearchMode {
    #[default]
    Contains,
    StartsWith,
}

impl SearchMode {
    pub fn matches(self, text: &str, query: &str) -> bool {
        match self {
            Self::Contains => text.contains(query),
            Self::StartsWith => text.starts_with(query),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub search_mode: SearchMode,
    pub history_shortcut: Option<String>,
    pub buffer_mib: usize,
    pub storage_mib: usize,
    pub max_entries: usize,
    pub save_text: bool,
    pub save_files: bool,
    pub save_images: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            search_mode: SearchMode::default(),
            history_shortcut: Some(crate::platform::default_shortcut().to_owned()),
            buffer_mib: 4,
            storage_mib: 512,
            max_entries: 10_000,
            save_text: true,
            save_files: true,
            save_images: true,
        }
    }
}

impl Settings {
    pub fn validated(mut self) -> Self {
        self.buffer_mib = self.buffer_mib.clamp(1, 64);
        self.storage_mib = self.storage_mib.clamp(1, 4096);
        self.max_entries = self.max_entries.clamp(1, 50_000);
        self
    }
}
