use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use semver::Version;
use windows_registry::CURRENT_USER;

use super::CURRENT_VERSION;

const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Clipo";

pub(crate) fn target() -> Result<PathBuf> {
    let key = CURRENT_USER.open(r"Software\Clipo")?;
    let installed = Path::new(&key.get_string("InstallDir")?)
        .join("Clipo.exe")
        .canonicalize()?;
    let executable = std::env::current_exe()?;
    ensure!(
        installed == executable.canonicalize()?,
        "Clipo is not running from its registered installation"
    );
    Ok(executable)
}

pub(super) fn install(executable: &Path, package: &Path, version: &Version) -> Result<()> {
    ensure!(target()? == executable, "The installed application moved");
    let status = CURRENT_USER.open(UNINSTALL_KEY)?;
    ensure!(
        status.get_string("DisplayVersion")? == CURRENT_VERSION,
        "The installed version has changed"
    );
    let dir = executable
        .parent()
        .context("Missing installation directory")?;
    let status = Command::new(package)
        .arg("/S")
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .current_dir(dir)
        .status()?;
    ensure!(status.success(), "Clipo installer exited with {status}");
    ensure!(
        CURRENT_USER
            .open(UNINSTALL_KEY)?
            .get_string("DisplayVersion")?
            == version.to_string(),
        "The installer did not register the new version"
    );
    Ok(())
}

pub(crate) fn remove_previous_executable() {
    if let Ok(executable) = target() {
        let _ = std::fs::remove_file(executable.with_extension("exe.old"));
    }
}
