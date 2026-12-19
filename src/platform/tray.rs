use std::sync::Arc;

use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

const HISTORY: &str = "clipo.history";
const SETTINGS: &str = "clipo.settings";
const QUIT: &str = "clipo.quit";

pub(super) enum TrayAction {
    OpenHistory,
    OpenSettings,
    Quit,
}

pub(super) fn create(on_action: impl Fn(TrayAction) + Send + Sync + 'static) -> Option<TrayIcon> {
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let action = match event.id.0.as_str() {
            HISTORY => TrayAction::OpenHistory,
            SETTINGS => TrayAction::OpenSettings,
            QUIT => TrayAction::Quit,
            _ => return,
        };
        on_action(action);
    })));

    let menu = Menu::new();
    let history = MenuItem::with_id(HISTORY, "Clipboard History", true, None);
    let settings = MenuItem::with_id(SETTINGS, "Settings…", true, None);
    let quit = MenuItem::with_id(QUIT, "Quit Clipo", true, None);
    if let Err(error) =
        menu.append_items(&[&history, &settings, &PredefinedMenuItem::separator(), &quit])
    {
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
    let builder = if cfg!(target_os = "macos") {
        builder.with_icon_templated(icon)
    } else {
        builder.with_icon(icon)
    };
    match builder.build() {
        Ok(tray) => Some(tray),
        Err(error) => {
            eprintln!("Clipo could not add its status icon: {error}");
            None
        }
    }
}

fn icon_pixels() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(20 * 20 * 4);
    for y in 0..20 {
        for x in 0..20 {
            let box_edge = (4..16).contains(&x)
                && (4..18).contains(&y)
                && (x == 4 || x == 15 || y == 4 || y == 17);
            let clip = (8..12).contains(&x) && (2..6).contains(&y);
            let line = (7..13).contains(&x) && (y == 9 || y == 12 || y == 15);
            let alpha = if box_edge || clip || line { 255 } else { 0 };
            pixels.extend_from_slice(&[82, 125, 191, alpha]);
        }
    }
    pixels
}
