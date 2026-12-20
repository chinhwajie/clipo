pub(crate) mod file;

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

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ThemeMode {
    #[default]
    FollowSystem,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct HistoryGeometry {
    pub width: u32,
    pub height: u32,
    pub split_permille: u16,
}

impl HistoryGeometry {
    pub const MIN_WIDTH: u32 = 360;
    pub const MIN_HEIGHT: u32 = 230;

    fn validated(mut self) -> Self {
        self.width = self.width.clamp(Self::MIN_WIDTH, 16_384);
        self.height = self.height.clamp(Self::MIN_HEIGHT, 16_384);
        self.split_permille = self.split_permille.clamp(1, 999);
        self
    }
}

impl Default for HistoryGeometry {
    fn default() -> Self {
        Self {
            width: 640,
            height: 460,
            split_permille: 610,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub search_mode: SearchMode,
    pub theme: ThemeMode,
    pub history_geometry: HistoryGeometry,
    pub show_history_preview: bool,
    pub auto_check_updates: bool,
    #[cfg(target_os = "macos")]
    pub hold_to_quit: bool,
    #[serde(rename = "hide_dock_icon")]
    pub hide_taskbar_icon: bool,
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
            theme: ThemeMode::default(),
            history_geometry: HistoryGeometry::default(),
            show_history_preview: true,
            auto_check_updates: true,
            #[cfg(target_os = "macos")]
            hold_to_quit: true,
            hide_taskbar_icon: false,
            history_shortcut: Some(crate::platform::shortcut_labels::default_shortcut().to_owned()),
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
        self.history_geometry = self.history_geometry.validated();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_preferences_are_compatible_with_existing_settings() {
        let defaults: Settings = serde_json::from_str(r#"{"max_entries":500}"#).unwrap();
        assert!(defaults.history_geometry == HistoryGeometry::default());
        assert!(defaults.show_history_preview);
        assert!(defaults.auto_check_updates);
        assert!(!defaults.hide_taskbar_icon);
        #[cfg(target_os = "macos")]
        assert!(defaults.hold_to_quit);

        let settings = Settings {
            history_geometry: HistoryGeometry {
                width: 790,
                height: 540,
                split_permille: 425,
            },
            show_history_preview: false,
            auto_check_updates: false,
            hide_taskbar_icon: true,
            ..defaults
        };
        let data = serde_json::to_vec(&settings).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&data).unwrap()["hide_dock_icon"],
            true
        );
        let restored = serde_json::from_slice::<Settings>(&data)
            .unwrap()
            .validated();
        assert!(restored.history_geometry == settings.history_geometry);
        assert!(!restored.show_history_preview);
        assert!(!restored.auto_check_updates);
        assert!(restored.hide_taskbar_icon);
    }
}
