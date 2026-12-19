#[cfg(target_os = "macos")]
pub(crate) mod clipboard;
#[cfg(target_os = "windows")]
#[path = "platform/clipboard_windows.rs"]
pub(crate) mod clipboard;
pub(crate) mod desktop;
pub(crate) mod focus;
mod hotkey;
#[cfg(target_os = "macos")]
pub(crate) mod login;
pub(crate) mod placement;
mod tray;
#[cfg(target_os = "windows")]
pub(crate) mod window_icon;

use gpui::{Keystroke, OperatingSystem, Rgba};

#[cfg(any(target_os = "macos", target_os = "windows"))]
type ClipboardRead = Result<
    (
        isize,
        Result<Option<crate::application::history::Payload>, &'static str>,
    ),
    &'static str,
>;

fn operating_system() -> OperatingSystem {
    #[cfg(target_os = "macos")]
    return OperatingSystem::Mac;
    #[cfg(target_os = "windows")]
    return OperatingSystem::Windows;
    #[cfg(target_os = "linux")]
    return OperatingSystem::Linux;
}

pub(crate) fn shortcut_keys(binding: &str) -> Vec<String> {
    let os = operating_system();
    let Ok(mut stroke) = Keystroke::parse_with_os(binding, os) else {
        return vec![binding.to_owned()];
    };
    let modifiers = std::mem::take(&mut stroke.modifiers);
    let (control, alt, platform, shift) = match os {
        OperatingSystem::Mac => ("⌃", "⌥", "⌘", "⇧"),
        OperatingSystem::Windows => ("Ctrl", "Alt", "Win", "Shift"),
        _ => ("Ctrl", "Alt", "Super", "Shift"),
    };
    [
        (modifiers.function, "Fn"),
        (modifiers.control, control),
        (modifiers.alt, alt),
        (modifiers.platform, platform),
        (modifiers.shift, shift),
    ]
    .into_iter()
    .filter(|(pressed, _)| *pressed)
    .map(|(_, label)| label.to_owned())
    .chain(std::iter::once(stroke.display(os).to_string()))
    .collect()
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
