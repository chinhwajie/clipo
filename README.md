# Clipo

Clipo is a lightweight clipboard history app built with Rust and GPUI. It keeps your recent copies within reach so you can find and reuse them from any app.

## Features

- **Keyboard-first.** Open history with a configurable shortcut, search as you type, and restore an item to the clipboard with Enter.
- **Text, screenshots, and files.** Keep plain text, images copied directly to the clipboard, and references to files and folders. Copying the same text or file references again moves the existing entry to the top.
- **Clipboard capture and replay on macOS, Windows, and Linux.** Clipo saves new copies in history and puts selected items back on the system clipboard so you can paste them into another app.
- **Responsive history.** The app checks for new clipboard contents when you open history, so your latest copy can appear while it is still being saved.
- **Adjustable preview.** Expand the preview beside the list. Clipo remembers your window size, divider position, and preview preference.
- **Local storage.** History stays on your device. Choose which types to capture and set limits for saved data and history length.

## Usage

Download Clipo from [GitHub Releases](https://github.com/chinhwajie/clipo/releases). Packages are available for Apple Silicon Macs, Windows x64, and Ubuntu 24.04 amd64.

On Linux, clipboard capture and replay work on X11 and Wayland compositors that expose the `ext-data-control-v1` or `wlr-data-control-unstable-v1` protocol. On GNOME Wayland, enable **Clipo Clipboard Bridge** in the Extensions app before launching Clipo. The Linux package includes this extension. If it does not appear after installation, sign out and back in.

1. Launch Clipo and copy something.
2. Press **⌘ ;** on macOS or **Ctrl + ;** on Windows and Linux X11. You can also choose **Clipboard History** from the menu bar or tray icon. On Wayland, use the tray menu or the in-app shortcut.
3. Type to search and press **↑** or **↓** to select an item. With an empty search field, press **→** to open the preview or **←** to close it.
4. Press **Enter** to put the selected item back on the clipboard. Then paste it in the app where you need it.

Open **Settings** from the Clipo icon to change the shortcut, appearance, capture options, storage limits, or update checks.

On Ubuntu, install the [Linux build dependencies](packaging/linux/install-build-deps.sh) before running Clipo from source with `cargo run --locked`. The GTK4 interface uses libadwaita for the history, settings, and about windows.

Clipo downloads and installs updates in the background on macOS and Windows. Choose **Restart Now** when the update is ready. On Ubuntu, Clipo downloads the update and asks for system authorization when you choose **Install Update**.

## License

Clipo is released under the [MIT License](LICENSE).
