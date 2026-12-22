<img src="assets/clipo-icon-256.png" alt="Clipo app icon" width="96">

# Clipo

Clipo is a lightweight clipboard history app for macOS, Windows, and Linux. It keeps your recent copies within reach so you can find and reuse them from any app.

[Download Clipo](https://github.com/chinhwajie/clipo/releases/latest) · [Report an issue](https://github.com/chinhwajie/clipo/issues)

<img src="assets/clipo-history.png" alt="Clipo on macOS showing a searchable clipboard history list beside the selected item's preview" width="720">

## Features

- **Keyboard-first.** Open history with a configurable shortcut, search as you type, and restore an item to the clipboard with Enter.
- **Text, screenshots, and files.** Keep plain text, images copied directly to the clipboard, and references to files and folders. Copying the same text or file references again moves the existing entry to the top.
- **Clipboard capture and replay on macOS, Windows, and Linux.** Clipo saves new copies in history and puts selected items back on the system clipboard so you can paste them into another app.
- **Responsive history.** The app checks for new clipboard contents when you open history, so your latest copy can appear while it is still being saved.
- **Adjustable preview.** Expand the preview beside the list. Clipo remembers your window size, divider position, and preview preference.
- **Local storage.** History stays on your device. Choose which types to capture and set limits for saved data and history length.

## Install

Choose the package for your platform on the [latest release](https://github.com/chinhwajie/clipo/releases/latest).

| Platform | Package | Installation |
| --- | --- | --- |
| macOS (Apple silicon) | `.dmg` | Open the disk image and drag Clipo to Applications. |
| Windows (x64) | `.exe` | Run the installer. |
| Linux (x64, Debian-based) | `.deb` | Open the package with your software installer. |

On GNOME Wayland, if Clipo asks for clipboard access, enable the bundled **Clipo Clipboard Bridge** extension and restart Clipo.

## Keyboard shortcuts

Open Clipo, copy something in another app, and use the history shortcut. Type to search, select an item, then press Enter to put it back on your clipboard.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Open history (configurable) | `⌘ + ;` | `Ctrl + ;` |
| Move selection | `↑` / `↓` | `↑` / `↓` |
| Previous or next page | `⌥ + ↑` / `⌥ + ↓` | `Alt + ↑` / `Alt + ↓` |
| First or last page | `⌘ + ↑` / `⌘ + ↓` | `Ctrl + ↑` / `Ctrl + ↓` |
| Copy selected item | `Enter` | `Enter` |

## macOS benchmarks

Measured on a MacBook Pro with an Apple M1 Pro, 16 GB of RAM, and macOS 26.7.3, connected to power. Both apps ran natively on ARM64.

| Metric | Clipo 0.2.8 | Maccy 2.8.0 |
| --- | ---: | ---: |
| Warm launch, median | 168.6 ms | 253.5 ms |
| Shortcut to first visible history window, median | 81.6 ms | 62.6 ms |
| Shortcut to stable history window, median | 314.8 ms | 545.8 ms |
| Idle physical memory footprint, median | 13.5 MiB | 43.0 MiB |
| Idle resident memory (RSS), median | 76.1 MiB | 144.9 MiB |
| CPU time over 60 seconds idle | 0.56 ms | 0.73 ms |
| Installed app bundle disk usage | 25.4 MiB | 11.0 MiB |

Warm launch measures the time from the launch request until AppKit reports launch complete, over 10 runs per app. History window timings use six runs per app after one warm-up. The stability metric measures from the shortcut press to the last visible change before a 110 ms quiet period. It includes visible animation and excludes the confirmation period.

The history tests used each app's existing settings and local history. Clipo was measured from app-filtered screen frames and Maccy from display frames cropped to its history window. Idle memory was sampled once per second for 60 seconds. That interval was too short to rank CPU usage or battery life. The installed Clipo bundle is ARM64-only, while Maccy's also contains x86-64 code.

## License

[MIT](LICENSE)
