pub(crate) mod appearance;
pub(crate) mod clipboard;
pub(crate) mod desktop;
pub(crate) mod focus;
mod global_shortcuts;
pub(crate) mod image_preview;
#[cfg(target_os = "macos")]
pub(crate) mod launch_at_login;
pub(crate) mod shortcut_labels;
mod tray;
pub(crate) mod window_placement;
