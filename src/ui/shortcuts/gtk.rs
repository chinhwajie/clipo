use adw::gdk;

pub(in crate::ui) fn binding(key: gdk::Key, modifiers: gdk::ModifierType) -> Option<String> {
    let mut parts = Vec::new();
    for (mask, name) in [
        (gdk::ModifierType::CONTROL_MASK, "ctrl"),
        (gdk::ModifierType::ALT_MASK, "alt"),
        (gdk::ModifierType::SHIFT_MASK, "shift"),
        (gdk::ModifierType::SUPER_MASK, "super"),
    ] {
        if modifiers.contains(mask) {
            parts.push(name);
        }
    }
    if !parts
        .iter()
        .any(|part| matches!(*part, "ctrl" | "alt" | "super"))
    {
        return None;
    }
    let key = key.to_lower();
    let key_name = key
        .to_unicode()
        .filter(|ch| !ch.is_control())
        .map(|ch| {
            if ch == ' ' {
                "space".to_owned()
            } else {
                ch.to_string()
            }
        })
        .or_else(|| {
            key.name()
                .filter(|name| name.starts_with('F') && name[1..].parse::<u8>().is_ok())
                .map(|name| name.to_lowercase())
        })?;
    parts.push(key_name.as_str());
    Some(parts.join("-"))
}
