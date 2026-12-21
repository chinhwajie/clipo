mod gpui;
#[cfg(target_os = "linux")]
pub(super) mod gtk;

pub(super) use self::gpui::AboutView;
