#[cfg(target_os = "linux")]
pub(super) mod gtk;
mod recording;

pub(super) use recording::ShortcutRecording;

use gpui::{App, Global, KeyBinding, KeyBindingContextPredicate, actions};

use crate::{core::settings::Settings, platform::desktop};

actions!(
    clipo,
    [
        FocusSearch,
        OpenSettings,
        CloseWindow,
        Quit,
        OpenAbout,
        CheckForUpdates
    ]
);
#[cfg(target_os = "macos")]
actions!(clipo, [QuitShortcut]);

pub(super) const HISTORY_KEY_CONTEXT: &str = "Clipo";
pub(super) const SETTINGS_KEY_CONTEXT: &str = "ClipoSettings";
pub(super) const RECORDING_KEY_CONTEXT: &str = "ClipoRecording";
const WINDOW_KEY_CONTEXT: &str = "Clipo || ClipoSettings || ClipoAbout";

impl Global for Settings {}

pub(super) fn initialize(settings: Settings, cx: &mut App) {
    if let Err(error) = install_keymap(
        settings.history_shortcut.as_deref(),
        RegistrationFailure::UseLocalBinding,
        cx,
    ) {
        eprintln!("Clipo could not configure the saved shortcut: {error}");
        install_base_keymap(None, cx);
    }
    cx.set_global(settings);
}

pub(super) fn change_history_shortcut(
    shortcut: Option<String>,
    cx: &mut App,
) -> Result<(), String> {
    install_keymap(
        shortcut.as_deref(),
        RegistrationFailure::PreserveBinding,
        cx,
    )?;
    cx.global_mut::<Settings>().history_shortcut = shortcut;
    Ok(())
}

enum RegistrationFailure {
    UseLocalBinding,
    PreserveBinding,
}

fn install_keymap(
    shortcut: Option<&str>,
    on_registration_failure: RegistrationFailure,
    cx: &mut App,
) -> Result<(), String> {
    let local_binding = shortcut
        .map(|shortcut| local_history_binding(shortcut, cx))
        .transpose()?;
    let registered = match desktop::set_shortcut(shortcut, cx) {
        Ok(registered) => registered,
        Err(error)
            if matches!(
                on_registration_failure,
                RegistrationFailure::UseLocalBinding
            ) =>
        {
            eprintln!("Clipo could not register its default system shortcut: {error}");
            false
        }
        Err(error) => return Err(error),
    };
    install_base_keymap(local_binding.filter(|_| !registered), cx);
    Ok(())
}

fn local_history_binding(shortcut: &str, cx: &App) -> Result<KeyBinding, String> {
    let (_, settings, close, quit) = base_shortcuts();
    if [settings, close, quit].contains(&shortcut) {
        return Err("This shortcut is already used by Clipo.".to_owned());
    }
    let context =
        KeyBindingContextPredicate::parse(WINDOW_KEY_CONTEXT).expect("valid window key context");
    let binding = KeyBinding::load(
        shortcut,
        Box::new(FocusSearch),
        Some(context.into()),
        true,
        None,
        cx,
    )
    .map_err(|error| error.to_string())?;
    if binding.keystrokes().len() != 1 {
        return Err("Choose a single shortcut.".to_owned());
    }
    Ok(binding)
}

fn install_base_keymap(history_binding: Option<KeyBinding>, cx: &mut App) {
    let (search, settings, close, quit) = base_shortcuts();
    #[cfg(target_os = "macos")]
    let quit = KeyBinding::new(quit, QuitShortcut, Some(WINDOW_KEY_CONTEXT));
    #[cfg(not(target_os = "macos"))]
    let quit = KeyBinding::new(quit, Quit, Some(WINDOW_KEY_CONTEXT));
    // Rebuild the app keymap so replacing or clearing a shortcut removes its
    // previous local binding as well.
    cx.clear_key_bindings();
    cx.bind_keys(
        [
            KeyBinding::new(search, FocusSearch, Some(HISTORY_KEY_CONTEXT)),
            KeyBinding::new(settings, OpenSettings, Some(WINDOW_KEY_CONTEXT)),
            KeyBinding::new(close, CloseWindow, Some(WINDOW_KEY_CONTEXT)),
            quit,
        ]
        .into_iter()
        .chain(history_binding),
    );
}

fn base_shortcuts() -> (&'static str, &'static str, &'static str, &'static str) {
    if cfg!(target_os = "macos") {
        ("cmd-f", "cmd-,", "cmd-w", "cmd-q")
    } else {
        ("ctrl-f", "ctrl-,", "ctrl-w", "ctrl-q")
    }
}
