mod gpui;
#[cfg(target_os = "linux")]
pub(super) mod gtk;
mod preferences;

pub(super) use self::gpui::SettingsView;
