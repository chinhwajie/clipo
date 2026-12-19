use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};

pub(super) struct GlobalShortcuts {
    manager: Option<GlobalHotKeyManager>,
    registered: Option<HotKey>,
}

impl GlobalShortcuts {
    pub fn new(on_pressed: impl Fn(u32) + Send + Sync + 'static) -> Self {
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                on_pressed(event.id);
            }
        }));

        let manager = if cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
        {
            None
        } else {
            match GlobalHotKeyManager::new() {
                Ok(manager) => Some(manager),
                Err(error) => {
                    eprintln!("Clipo could not initialize system shortcuts: {error}");
                    None
                }
            }
        };
        Self {
            manager,
            registered: None,
        }
    }

    /// Register the replacement before dropping the current shortcut. If the new
    /// combination is occupied, keep the existing registration.
    pub fn replace(&mut self, binding: Option<&str>) -> Result<bool, String> {
        let Some(manager) = &self.manager else {
            return Ok(false);
        };
        let replacement = binding.map(parse_hotkey).transpose()?;
        if self.registered == replacement {
            return Ok(replacement.is_some());
        }

        if let Some(replacement) = replacement {
            manager
                .register(replacement)
                .map_err(|error| error.to_string())?;
        }
        if let Some(current) = self.registered
            && let Err(error) = manager.unregister(current)
        {
            if let Some(replacement) = replacement {
                let _ = manager.unregister(replacement);
            }
            return Err(error.to_string());
        }
        self.registered = replacement;
        Ok(replacement.is_some())
    }

    pub fn is_registered(&self) -> bool {
        self.registered.is_some()
    }

    pub fn matches(&self, id: u32) -> bool {
        self.registered.is_some_and(|shortcut| shortcut.id() == id)
    }
}

fn parse_hotkey(binding: &str) -> Result<HotKey, String> {
    let stroke =
        gpui::Keystroke::parse_with_os(binding, super::shortcut_labels::operating_system())
            .map_err(|error| error.to_string())?;
    let modifiers = stroke.modifiers;
    let mut keys = Vec::with_capacity(5);
    if modifiers.control {
        keys.push("Ctrl");
    }
    if modifiers.alt {
        keys.push("Alt");
    }
    if modifiers.shift {
        keys.push("Shift");
    }
    if modifiers.platform {
        keys.push("Super");
    }
    if modifiers.function {
        return Err("Fn shortcuts are not supported by the system registrar.".into());
    }
    keys.push(stroke.key.as_str());
    keys.join("+")
        .parse::<HotKey>()
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use global_hotkey::hotkey::{Code, Modifiers};

    #[test]
    fn maps_platform_default_and_recorded_shortcuts_to_system_keys() {
        let default = parse_hotkey(crate::platform::shortcut_labels::default_shortcut()).unwrap();
        assert_eq!(default.key, Code::Semicolon);
        let expected = if cfg!(target_os = "macos") {
            Modifiers::META
        } else {
            Modifiers::CONTROL
        };
        assert!(default.mods.contains(expected));

        let recorded = parse_hotkey("ctrl-alt-k").unwrap();
        assert_eq!(recorded.key, Code::KeyK);
        assert_eq!(recorded.mods, Modifiers::CONTROL | Modifiers::ALT);
    }
}
