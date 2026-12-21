use crate::core::settings::{Settings, StorageLimit};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    General,
    Capture,
    Storage,
    Updates,
}

impl Section {
    pub const ALL: [Self; 4] = [Self::General, Self::Capture, Self::Storage, Self::Updates];

    #[cfg(target_os = "linux")]
    pub fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Capture => "capture",
            Self::Storage => "storage",
            Self::Updates => "updates",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Capture => "Capture",
            Self::Storage => "Storage",
            Self::Updates => "Updates",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum CaptureKind {
    Text,
    Images,
    Files,
}

impl CaptureKind {
    pub const ALL: [Self; 3] = [Self::Text, Self::Images, Self::Files];

    pub fn enabled(self, settings: &Settings) -> bool {
        match self {
            Self::Text => settings.save_text,
            Self::Images => settings.save_images,
            Self::Files => settings.save_files,
        }
    }

    pub fn set_enabled(self, settings: &mut Settings, enabled: bool) {
        match self {
            Self::Text => settings.save_text = enabled,
            Self::Images => settings.save_images = enabled,
            Self::Files => settings.save_files = enabled,
        }
    }
}

pub(super) fn storage_title(limit: StorageLimit) -> &'static str {
    match limit {
        StorageLimit::Buffer => "Write buffer",
        StorageLimit::SavedContent => "Saved content",
        StorageLimit::Entries => "History length",
    }
}
