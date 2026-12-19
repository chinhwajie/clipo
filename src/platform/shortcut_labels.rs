use gpui::{Keystroke, OperatingSystem};

pub(super) fn operating_system() -> OperatingSystem {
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
