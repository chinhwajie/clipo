use gpui::Rgba;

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
