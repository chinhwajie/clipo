pub(crate) mod desktop;
pub(crate) mod focus;
mod hotkey;
pub(crate) mod placement;
mod tray;

use gpui::{App, ClipboardItem, Keystroke, OperatingSystem, Rgba};

pub(crate) fn copy_text(text: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
}

fn operating_system() -> OperatingSystem {
    #[cfg(target_os = "macos")]
    return OperatingSystem::Mac;
    #[cfg(target_os = "windows")]
    return OperatingSystem::Windows;
    #[cfg(target_os = "linux")]
    return OperatingSystem::Linux;
}

pub(crate) fn shortcut_label(binding: &str) -> String {
    let os = operating_system();
    Keystroke::parse_with_os(binding, os)
        .map(|stroke| stroke.display(os).to_string())
        .unwrap_or_else(|_| binding.to_owned())
}

pub(crate) fn shortcut_binding(keystroke: &Keystroke) -> String {
    keystroke.unparse(operating_system())
}

pub(crate) fn default_shortcut() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-;"
    } else {
        "ctrl-;"
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn system_accent() -> Option<Rgba> {
    use objc2_app_kit::{NSColor, NSColorSpace};

    let color =
        NSColor::controlAccentColor().colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some(Rgba {
        r: color.redComponent() as f32,
        g: color.greenComponent() as f32,
        b: color.blueComponent() as f32,
        a: 1.,
    })
}

#[cfg(target_os = "windows")]
pub(crate) fn system_accent() -> Option<Rgba> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    let color = UISettings::new()
        .ok()?
        .GetColorValue(UIColorType::Accent)
        .ok()?;
    Some(Rgba {
        r: f32::from(color.R) / 255.,
        g: f32::from(color.G) / 255.,
        b: f32::from(color.B) / 255.,
        a: 1.,
    })
}

#[cfg(target_os = "linux")]
pub(crate) fn system_accent() -> Option<Rgba> {
    None
}
