#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
mod core;
mod platform;
mod ui;

use gpui::{App, Menu, MenuItem};

use platform::desktop::{self, DesktopCommand, DesktopEvent};
use ui::{CheckForUpdates, CloseWindow, FocusSearch, OpenAbout, OpenSettings, Quit};

fn run_desktop_command(command: DesktopCommand, cx: &mut App) {
    match command {
        DesktopCommand::OpenHistory => ui::show_history(cx),
        DesktopCommand::OpenSettings => ui::show_settings(cx),
        DesktopCommand::OpenAbout => ui::show_about(cx),
        DesktopCommand::CheckForUpdates => ui::check_for_updates(cx),
        DesktopCommand::OpenUpdateFromTray => ui::open_update_from_tray(cx),
        DesktopCommand::Quit => cx.quit(),
    }
}

fn main() {
    let Ok(root) = core::settings::file::data_directory() else {
        eprintln!("Clipo cannot open its data folder.");
        return;
    };
    #[cfg(target_os = "windows")]
    let _instance_lock = match desktop::lock_instance(&root) {
        Ok(Some(lock)) => lock,
        Ok(None) => return,
        Err(error) => {
            eprintln!("Clipo could not acquire the instance lock: {error}");
            return;
        }
    };
    #[cfg(target_os = "windows")]
    core::updates::remove_previous_executable();
    let settings = core::settings::file::load(&root).unwrap_or_else(|_| {
        eprintln!("Could not load settings. Using defaults.");
        Default::default()
    });
    let app = desktop::application(&settings);
    app.run(move |cx: &mut App| {
        let desktop_events = desktop::initialize(cx);
        let (history, events) = core::history::HistoryService::start(root, settings.clone(), None);
        ui::initialize(history, events, settings, cx);
        cx.spawn(async move |cx| {
            while let Ok(event) = desktop_events.recv().await {
                cx.update(|cx| match event {
                    DesktopEvent::Command(command) => run_desktop_command(command, cx),
                    DesktopEvent::ShortcutPressed(id) if desktop::matches_shortcut(id, cx) => {
                        run_desktop_command(DesktopCommand::OpenHistory, cx);
                    }
                    DesktopEvent::ShortcutPressed(_) => {}
                    #[cfg(target_os = "macos")]
                    DesktopEvent::ForegroundChanged(application) => {
                        ui::dismiss_history_on_app_switch(&application, cx);
                    }
                });
            }
        })
        .detach();
        cx.on_action(|_: &FocusSearch, cx| {
            cx.defer(|cx| run_desktop_command(DesktopCommand::OpenHistory, cx))
        });
        cx.on_action(|_: &OpenSettings, cx| {
            cx.defer(|cx| run_desktop_command(DesktopCommand::OpenSettings, cx))
        });
        cx.on_action(|_: &OpenAbout, cx| {
            cx.defer(|cx| run_desktop_command(DesktopCommand::OpenAbout, cx))
        });
        cx.on_action(|_: &CheckForUpdates, cx| {
            cx.defer(|cx| run_desktop_command(DesktopCommand::CheckForUpdates, cx))
        });
        cx.on_action(|_: &Quit, cx| run_desktop_command(DesktopCommand::Quit, cx));
        #[cfg(target_os = "macos")]
        cx.on_action(|_: &ui::QuitShortcut, cx| cx.defer(ui::quit_from_shortcut));

        if cfg!(target_os = "macos") {
            cx.set_menus([
                Menu::new("Clipo").items([
                    MenuItem::action("About Clipo", OpenAbout),
                    MenuItem::action("Check for Updates…", CheckForUpdates),
                    MenuItem::separator(),
                    MenuItem::action("Settings…", OpenSettings),
                    MenuItem::separator(),
                    MenuItem::action("Quit Clipo", Quit),
                ]),
                Menu::new("History").items([
                    MenuItem::action("Search History", FocusSearch),
                    MenuItem::action("Close Window", CloseWindow),
                ]),
            ]);
        }
    });
}
