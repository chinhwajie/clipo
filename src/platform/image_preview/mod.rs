#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod portable;

#[cfg(target_os = "macos")]
pub(crate) use macos::load;
#[cfg(not(target_os = "macos"))]
pub(crate) use portable::load;

const PREVIEW_EDGE: u32 = 384;
const MAX_SOURCE_EDGE: u32 = 16_384;
