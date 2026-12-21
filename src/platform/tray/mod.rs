use std::sync::Arc;

#[cfg(target_os = "windows")]
mod windows_menu;

use super::desktop::DesktopCommand;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

const HISTORY: &str = "clipo.history";
const SETTINGS: &str = "clipo.settings";
const ABOUT: &str = "clipo.about";
const CHECK_UPDATES: &str = "clipo.check-updates";
const QUIT: &str = "clipo.quit";

pub(super) struct StatusMenu {
    #[cfg(target_os = "windows")]
    _theme: Option<windows_menu::MenuTheme>,
    _tray: TrayIcon,
    check_updates: MenuItem,
}

impl StatusMenu {
    pub fn set_update_label(&self, label: &str) {
        self.check_updates.set_text(label);
    }
}

pub(super) fn create(
    on_command: impl Fn(DesktopCommand) + Send + Sync + 'static,
) -> Option<StatusMenu> {
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let command = match event.id.0.as_str() {
            HISTORY => DesktopCommand::OpenHistory,
            SETTINGS => DesktopCommand::OpenSettings,
            ABOUT => DesktopCommand::OpenAbout,
            CHECK_UPDATES => DesktopCommand::OpenUpdateFromTray,
            QUIT => DesktopCommand::Quit,
            _ => return,
        };
        on_command(command);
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

    let icon = match status_icon() {
        Ok(icon) => icon,
        Err(error) => {
            eprintln!("Clipo could not create the status icon: {error}");
            return None;
        }
    };
    let builder = TrayIconBuilder::new()
        .with_id("clipo")
        .with_menu(Box::new(menu.clone()))
        .with_tooltip("Clipo")
        .with_menu_on_left_click(true);
    #[cfg(target_os = "macos")]
    let builder = builder.with_icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let builder = builder.with_icon(icon);
    match builder.build() {
        Ok(tray) => Some(StatusMenu {
            #[cfg(target_os = "windows")]
            _theme: windows_menu::MenuTheme::attach(&tray, &menu),
            _tray: tray,
            check_updates,
        }),
        Err(error) => {
            eprintln!("Clipo could not add its status icon: {error}");
            None
        }
    }
}

#[cfg(target_os = "windows")]
fn status_icon() -> anyhow::Result<Icon> {
    // Use the system's small-icon dimensions for the embedded tray resource.
    Ok(Icon::from_resource(2, None)?)
}

#[cfg(target_os = "linux")]
fn status_icon() -> anyhow::Result<Icon> {
    // Share the Windows tray artwork so both platforms use the same outline.
    let icon = image::load_from_memory_with_format(
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/packaging/windows/clipo-tray.ico"
        )),
        image::ImageFormat::Ico,
    )?
    .into_rgba8();
    let (width, height) = icon.dimensions();
    Ok(Icon::from_rgba(icon.into_raw(), width, height)?)
}

#[cfg(target_os = "macos")]
fn status_icon() -> anyhow::Result<Icon> {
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
    let pixels = glyph
        .into_iter()
        .flat_map(|row| row.bytes())
        .flat_map(|pixel| [113, 131, 164, if pixel == b'#' { 255 } else { 0 }])
        .collect();
    Ok(Icon::from_rgba(pixels, 20, 20)?)
}
