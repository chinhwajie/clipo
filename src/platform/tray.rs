use std::sync::Arc;

use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

const HISTORY: &str = "clipo.history";
const SETTINGS: &str = "clipo.settings";
const ABOUT: &str = "clipo.about";
const CHECK_UPDATES: &str = "clipo.check-updates";
const QUIT: &str = "clipo.quit";

pub(super) enum TrayAction {
    OpenHistory,
    OpenSettings,
    OpenAbout,
    CheckForUpdates,
    Quit,
}

pub(super) struct StatusMenu {
    _tray: TrayIcon,
    check_updates: MenuItem,
}

impl StatusMenu {
    pub fn indicate_update(&self, available: bool) {
        self.check_updates.set_text(if available {
            "Update Available…"
        } else {
            "Check for Updates…"
        });
    }
}

pub(super) fn create(on_action: impl Fn(TrayAction) + Send + Sync + 'static) -> Option<StatusMenu> {
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let action = match event.id.0.as_str() {
            HISTORY => TrayAction::OpenHistory,
            SETTINGS => TrayAction::OpenSettings,
            ABOUT => TrayAction::OpenAbout,
            CHECK_UPDATES => TrayAction::CheckForUpdates,
            QUIT => TrayAction::Quit,
            _ => return,
        };
        on_action(action);
    })));

    let menu = Menu::new();
    let history = MenuItem::with_id(HISTORY, "Clipboard History", true, None);
    let settings = MenuItem::with_id(SETTINGS, "Settings…", true, None);
    let about = MenuItem::with_id(ABOUT, "About Clipo", true, None);
    let check_updates = MenuItem::with_id(CHECK_UPDATES, "Check for Updates…", true, None);
    let quit = MenuItem::with_id(QUIT, "Quit Clipo", true, None);
    if let Err(error) = menu.append_items(&[
        &history,
        &settings,
        &PredefinedMenuItem::separator(),
        &about,
        &check_updates,
        &PredefinedMenuItem::separator(),
        &quit,
    ]) {
        eprintln!("Clipo could not create the status menu: {error}");
        return None;
    }

    let icon = match Icon::from_rgba(icon_pixels(), 20, 20) {
        Ok(icon) => icon,
        Err(error) => {
            eprintln!("Clipo could not create the status icon: {error}");
            return None;
        }
    };
    let builder = TrayIconBuilder::new()
        .with_id("clipo")
        .with_menu(Box::new(menu))
        .with_tooltip("Clipo")
        .with_menu_on_left_click(true);
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon);
    match builder.build() {
        Ok(tray) => Some(StatusMenu {
            _tray: tray,
            check_updates,
        }),
        Err(error) => {
            eprintln!("Clipo could not add its status icon: {error}");
            None
        }
    }
}

fn icon_pixels() -> Vec<u8> {
    // The alpha mask separates the cards and keeps the slot readable in a
    // system-tinted status icon on both light and dark menu bars.
    let glyph = [
        "....................",
        "....................",
        "....................",
        ".......#########....",
        ".......##########...",
        "...............##...",
        "....#########..##...",
        "...###########.##...",
        "...###########.##...",
        "...##.......##.##...",
        "...###########.##...",
        "...###########.##...",
        "...###########.##...",
        "...###########.##...",
        "...###########......",
        "...###########......",
        "....#########.......",
        "....................",
        "....................",
        "....................",
    ];
    glyph
        .into_iter()
        .flat_map(|row| row.bytes())
        .flat_map(|pixel| [113, 131, 164, if pixel == b'#' { 255 } else { 0 }])
        .collect()
}
