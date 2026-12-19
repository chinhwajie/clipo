mod application;
mod platform;
mod presentation;
mod storage;

use gpui::{App, Menu, MenuItem, QuitMode};

use platform::desktop::{self, DesktopEvent};
use presentation::{CloseWindow, FocusSearch, OpenSettings, Quit};

fn main() {
    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx: &mut App| {
            let desktop_events = desktop::initialize(cx);
            presentation::initialize(storage::SampleHistory::new(), cx);
            cx.spawn(async move |cx| {
                while let Ok(event) = desktop_events.recv().await {
                    cx.update(|cx| match event {
                        DesktopEvent::OpenHistory => presentation::show_history(cx),
                        DesktopEvent::OpenSettings => presentation::show_settings(cx),
                        DesktopEvent::Quit => cx.quit(),
                        DesktopEvent::ShortcutPressed(id) if desktop::matches_shortcut(id, cx) => {
                            presentation::show_history(cx);
                        }
                        DesktopEvent::ShortcutPressed(_) => {}
                        #[cfg(target_os = "macos")]
                        DesktopEvent::ForegroundChanged(application) => {
                            presentation::dismiss_history_on_app_switch(&application, cx);
                        }
                    });
                }
            })
            .detach();
            cx.on_action(|_: &FocusSearch, cx| cx.defer(presentation::show_history));
            cx.on_action(|_: &OpenSettings, cx| cx.defer(presentation::show_settings));
            cx.on_action(|_: &Quit, cx| cx.quit());

            if cfg!(target_os = "macos") {
                cx.set_menus([
                    Menu::new("Clipo").items([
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

            presentation::show_history(cx);
        });
}
