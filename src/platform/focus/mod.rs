#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::ExternalApplication;
#[cfg(target_os = "macos")]
pub(super) use macos::ApplicationActivationObserver;
#[cfg(target_os = "macos")]
pub(crate) use macos::{ExternalApplication, composition_input_source};
#[cfg(target_os = "windows")]
pub(crate) use windows::ExternalApplication;
