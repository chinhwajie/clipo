use std::{ffi::OsString, os::windows::ffi::OsStrExt};

use ::windows::{
    Win32::Foundation::ERROR_FILE_NOT_FOUND,
    core::{HRESULT, HSTRING},
};
use anyhow::{Result, ensure};
use windows_registry::CURRENT_USER;

// Keep the entry name in sync with the NSIS installer.
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const ENTRY: &str = "Clipo";

pub(crate) fn registered() -> Result<bool> {
    // Windows can disable a registered entry without removing its Run value.
    match CURRENT_USER
        .open(RUN_KEY)
        .and_then(|key| key.get_type(ENTRY))
    {
        Ok(_) => Ok(true),
        Err(error) if error.code() == HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn register() -> Result<()> {
    let executable = crate::core::updates::install_target()?;
    let mut command = OsString::from("\"");
    command.push(executable);
    command.push("\"");
    let command: Vec<u16> = command.encode_wide().collect();
    ensure!(command.len() <= 260, "Clipo's startup command is too long");
    CURRENT_USER
        .create(RUN_KEY)?
        .set_hstring(ENTRY, &HSTRING::from_wide(&command))?;
    Ok(())
}
