#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod payload;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux::Board;
#[cfg(target_os = "linux")]
pub(crate) use linux::{gnome_desktop, set_gnome_dock_icon_hidden};
#[cfg(target_os = "macos")]
pub(crate) use macos::Board;
#[cfg(target_os = "windows")]
use windows::Board;
#[cfg(all(test, target_os = "windows"))]
pub(crate) use windows::bitmap;

/// An outer error leaves the version pending for retry. An inner error belongs
/// to a captured version and consumes it, just like an unsupported payload.
type ClipboardRead = Result<
    (
        isize,
        Result<Option<crate::core::history::Payload>, &'static str>,
    ),
    &'static str,
>;

pub(crate) fn initial_version(name: Option<&str>) -> isize {
    #[cfg(target_os = "macos")]
    return Board::open(name).version();
    #[cfg(not(target_os = "macos"))]
    let _ = name;
    #[cfg(target_os = "windows")]
    return windows::version();
    #[cfg(target_os = "linux")]
    return 0;
}

#[cfg(target_os = "macos")]
pub(crate) fn open(name: Option<&str>) -> Result<Board, &'static str> {
    Ok(capture_scope(|| Board::open(name)))
}

#[cfg(target_os = "windows")]
pub(crate) fn open(_: Option<&str>) -> Result<Board, &'static str> {
    Board::open()
}

#[cfg(target_os = "macos")]
pub(crate) fn capture_scope<T>(work: impl FnOnce() -> T) -> T {
    objc2::rc::autoreleasepool(|_| work())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn capture_scope<T>(work: impl FnOnce() -> T) -> T {
    work()
}

#[cfg(target_os = "linux")]
pub(crate) fn open(_: Option<&str>) -> Result<Board, &'static str> {
    Board::open()
}
